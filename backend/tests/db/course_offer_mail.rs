//! Verify first publication and independent, recipient-scoped email and device delivery.
//! Ported from `scripts/course-offer-mail-db-tests.mjs`.

use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

fn user_email(id: &str) -> String {
    format!("{id}@example.invalid")
}

async fn service(db: &TestDatabase, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin;set local role service_role;select coalesce(to_jsonb(public.{name}({})),'null'::jsonb);commit;",
        args.join(",")
    ))
    .await
}

async fn prepare_email(db: &TestDatabase, lease: &Value) -> Result<Value, QaError> {
    let id = lease["id"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing id"))?;
    let token = lease["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing lease_token"))?;
    service(db, "prepare_notification_email", &[q(id), q(token)]).await
}

async fn finish_email(db: &TestDatabase, lease: &Value) -> Result<Value, QaError> {
    let id = lease["id"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing id"))?;
    let token = lease["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing lease_token"))?;
    service(
        db,
        "finish_notification_email",
        &[q(id), q(token), "'accepted'".to_owned()],
    )
    .await
}

async fn prepare_push(db: &TestDatabase, lease: &Value) -> Result<Value, QaError> {
    let id = lease["id"]
        .as_str()
        .ok_or_else(|| QaError::new("push lease missing id"))?;
    let token = lease["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("push lease missing lease_token"))?;
    service(db, "prepare_notification_push", &[q(id), q(token)]).await
}

async fn email_queue(db: &TestDatabase, job: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .sql_json(&format!(
            "
        select coalesce(jsonb_agg(jsonb_build_object('kind', n.kind, 'user', n.user_id, 'state', o.state, 'error', o.error_code)
          order by n.kind,n.user_id),'[]'::jsonb)
        from private.notification_email_outbox o join public.notifications n on n.id = o.notification_id
        where n.resource_id = {};
    ",
            q(job)
        ))
        .await?;
    Ok(val
        .as_array()
        .ok_or_else(|| QaError::new("email queue not array"))?
        .clone())
}

async fn rich_users(db: &TestDatabase, job: &str) -> Result<Vec<String>, QaError> {
    Ok(email_queue(db, job)
        .await?
        .into_iter()
        .filter(|row| row["kind"] == "course_offer_published")
        .map(|row| row["user"].as_str().expect("queue user string").to_owned())
        .collect())
}

async fn push_queue(db: &TestDatabase, job: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .sql_json(&format!(
            "
    select coalesce(jsonb_agg(jsonb_build_object('id', o.id, 'user', n.user_id,
      'kind', n.kind, 'state', o.state) order by n.user_id),'[]'::jsonb)
    from private.notification_push_outbox o join public.notifications n on n.id = o.notification_id
    where n.resource_id = {};",
            q(job)
        ))
        .await?;
    Ok(val
        .as_array()
        .ok_or_else(|| QaError::new("push queue not array"))?
        .clone())
}

async fn publish_job(db: &TestDatabase, job: &str) -> Result<(), QaError> {
    db.sql(&format!(
        "update public.jobs set status='published' where id={}",
        q(job)
    ))
    .await?;
    Ok(())
}

async fn job_period(db: &TestDatabase, job: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select json_build_object(
      'starts_at', min(starts_at), 'ends_at', max(ends_at),
      'time_zone', 'Europe/Berlin'
    ) from public.job_sessions where job_id={}",
        q(job)
    ))
    .await
}

struct CreateJobOptions<'a> {
    status: &'a str,
    internal: bool,
    restricted: bool,
    partial: bool,
    commission: bool,
}

impl Default for CreateJobOptions<'_> {
    fn default() -> Self {
        Self {
            status: "draft",
            internal: false,
            restricted: false,
            partial: false,
            commission: false,
        }
    }
}

async fn create_job(
    db: &TestDatabase,
    company: &str,
    topic: &str,
    title: &str,
    description: &str,
    opts: CreateJobOptions<'_>,
) -> Result<String, QaError> {
    let template = random_uuid();
    let run = random_uuid();
    let job = random_uuid();
    let amount = if opts.internal { 0 } else { 30 };
    let limit = if opts.partial { 1 } else { 2 };
    let commission_sql = if opts.commission {
        format!(
            "insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,
            platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version)
            values({},{},100,100,70,70,30,30,'AUD','role_split',30,60,1);",
            q(&job),
            q(company),
        )
    } else {
        String::new()
    };

    db.sql(&format!(
        "begin;
          insert into public.course_templates(id,title) values({},{});
          insert into public.course_runs(id,template_id,organisation_id,own_lecturers_only)
            values({},{},{},{});
          insert into public.jobs(id,course_run_id,title,description,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,company_internal)
            values({},{},{},{},'Fictional company','online',{},
              {amount},'AUD','fixed_total',{amount},'Fictional terms',{});
          insert into public.course_sessions(course_run_id,starts_at,ends_at)
            select {},now()+d*interval '1 day',now()+d*interval '1 day'+interval '1 hour' from generate_series(10,11) d;
          insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
            select {},id,starts_at,ends_at from public.course_sessions where course_run_id={}
            order by starts_at limit {limit};
          insert into public.job_requirements(job_id,topic_id) values({},{});
          {commission_sql}
        commit;",
        q(&template),
        q(title),
        q(&run),
        q(&template),
        q(company),
        opts.restricted,
        q(&job),
        q(&run),
        q(title),
        q(description),
        q(opts.status),
        opts.internal,
        q(&run),
        q(&job),
        q(&run),
        q(&job),
        q(topic),
    ))
    .await?;

    Ok(job)
}

#[tokio::test]
async fn db_course_offer_mail() {
    if !require_portal_test_mode("db_course_offer_mail") {
        return;
    }

    with_default_test_database("course_offer_mail_test", |db| async move {
        let matching = random_uuid();
        let broad = random_uuid();
        let opted_out = random_uuid();
        let no_updates = random_uuid();
        let inactive = random_uuid();
        let no_role = random_uuid();
        let unconfirmed = random_uuid();
        let different_area = random_uuid();
        let company = random_uuid();
        let topic = random_uuid();
        let manager = random_uuid();

        let title = "Linux-Workshop für Fortgeschrittene";
        let description = "Planung & Übungen\nZwei Termine.";

        let auth_users_sql = [
            &matching,
            &broad,
            &opted_out,
            &no_updates,
            &inactive,
            &no_role,
            &unconfirmed,
            &different_area,
            &manager,
        ]
        .iter()
        .map(|id| {
            let confirmed = if **id == unconfirmed { "null" } else { "now()" };
            format!("({},{},{confirmed})", q(id), q(&user_email(id)))
        })
        .collect::<Vec<_>>()
        .join(",");

        let user_roles_sql = [
            &matching,
            &broad,
            &opted_out,
            &no_updates,
            &inactive,
            &unconfirmed,
            &different_area,
        ]
        .iter()
        .map(|id| {
            let role = if **id == broad {
                "senior_lecturer"
            } else {
                "lecturer"
            };
            format!("({},{})", q(id), q(role))
        })
        .collect::<Vec<_>>()
        .join(",");

        let push_ids_sql = [
            &matching,
            &broad,
            &opted_out,
            &no_updates,
            &inactive,
            &no_role,
            &different_area,
        ]
        .iter()
        .map(|id| q(id))
        .collect::<Vec<_>>()
        .join(",");

        let topic_values_sql = [
            &matching,
            &broad,
            &opted_out,
            &no_updates,
            &inactive,
            &no_role,
            &unconfirmed,
        ]
        .iter()
        .map(|id| format!("({},{})", q(id), q(&topic)))
        .collect::<Vec<_>>()
        .join(",");

        db.sql(&format!(
            "
        insert into auth.users(id,email,email_confirmed_at) values
          {auth_users_sql};
        insert into public.user_roles(user_id,role) values
          {user_roles_sql},({},'admin');
        update public.profiles set active = false where id = {};
        update public.profiles set locale = 'de' where id = {};
        update private.delivery_preferences set email_enabled = false, version = 2
          where user_id = {};
        update private.notification_preferences set job_updates = false where user_id = {};
        update private.push_configuration set enabled = true;
        insert into private.push_subscriptions(user_id,endpoint,p256dh,auth_secret,device_token,label)
          select profile.id,'https://fcm.googleapis.com/' || profile.id::text,'fixture','fixture',gen_random_uuid(),'Fictional device'
          from public.profiles profile where profile.id in ({push_ids_sql});
        insert into public.organisations(id,name) values({},'Fictional company');
        insert into private.company_lecturers(organisation_id,lecturer_id) values({},{});
        insert into public.topics(id,kind,label_de,label_en) values({},'topic','Übung','Practice');
        insert into public.lecturer_topics(user_id,topic_id) values
          {topic_values_sql};
        insert into public.personal_events(user_id,title,starts_at,ends_at)
          values({},'Fictional conflict',now()+interval '9 days',now()+interval '12 days');
    ",
            q(&manager),
            q(&inactive),
            q(&broad),
            q(&opted_out),
            q(&no_updates),
            q(&company),
            q(&company),
            q(&broad),
            q(&topic),
            q(&broad),
        ))
        .await?;

        let draft = create_job(
            &db,
            &company,
            &topic,
            title,
            description,
            CreateJobOptions {
                commission: true,
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(email_queue(&db, &draft).await?, Vec::<Value>::new());
        assert_eq!(push_queue(&db, &draft).await?, Vec::<Value>::new());
        let version: i64 = db
            .sql(&format!(
                "select lifecycle_version from public.jobs where id = {}",
                q(&draft)
            ))
            .await?
            .trim()
            .parse()
            .map_err(|e| QaError::new(format!("parse lifecycle_version: {e}")))?;

        db.actor(
            &manager,
            &format!(
                "select public.manage_job_offer({},'published',{version},{},'{{}}'::jsonb)",
                q(&draft),
                q(&random_uuid())
            ),
        )
        .await?;

        let mut expected_rich = vec![matching.clone(), broad.clone()];
        expected_rich.sort();
        assert_eq!(rich_users(&db, &draft).await?, expected_rich);

        let mut expected_push = vec![matching.clone(), broad.clone(), opted_out.clone()];
        expected_push.sort();
        let actual_push: Vec<String> = push_queue(&db, &draft)
            .await?
            .into_iter()
            .filter(|row| row["kind"] == "course_offer_published")
            .map(|row| row["user"].as_str().expect("push user").to_owned())
            .collect();
        assert_eq!(actual_push, expected_push);

        let first_push_leases = service(&db, "lease_notification_push", &["20".to_owned()])
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("lease_notification_push not array"))?
            .clone();
        let mut push_tasks = JoinSet::new();
        for lease in first_push_leases {
            let db = db.clone();
            push_tasks.spawn(async move { prepare_push(&db, &lease).await });
        }
        let mut first_push_deliveries = Vec::new();
        while let Some(res) = push_tasks.join_next().await {
            let delivery = res.map_err(|e| QaError::new(format!("push task panicked: {e}")))??;
            if !delivery.is_null() && delivery != json!(false) {
                first_push_deliveries.push(delivery);
            }
        }
        assert_eq!(first_push_deliveries.len(), 3);
        for delivery in &first_push_deliveries {
            let mut keys: Vec<&str> = delivery
                .as_object()
                .expect("push delivery object")
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort_unstable();
            assert_eq!(
                keys,
                vec![
                    "device_token",
                    "id",
                    "lease_token",
                    "locale",
                    "subscription",
                ]
            );
        }

        // Eligible lecturers receive scoped offer notifications, not raw customer rows.
        assert_eq!(
            db.actor(
                &broad,
                &format!("select count(*) from public.jobs where id={}", q(&draft))
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.actor(
                &different_area,
                &format!("select count(*) from public.jobs where id={}", q(&draft))
            )
            .await?,
            "0"
        );
        let inbox = db
            .actor_json(&opted_out, "select public.notification_inbox()")
            .await?;
        assert_eq!(
            inbox["items"]
                .as_array()
                .expect("inbox items")
                .iter()
                .find(|item| item["kind"] == "course_offer_published")
                .and_then(|item| item["href"].as_str()),
            Some(format!("/jobs/{draft}").as_str())
        );

        let draft_period = job_period(&db, &draft).await?;
        let leases = service(&db, "lease_notification_emails", &["20".to_owned()])
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("lease_notification_emails not array"))?
            .clone();
        for lease in &leases {
            let delivery = prepare_email(&db, lease).await?;
            if delivery.is_null() || delivery == json!(false) {
                continue;
            }
            assert_eq!(delivery["kind"], "course_offer_published");
            let regular = delivery["recipient"].as_str() == Some(user_email(&matching).as_str());
            assert_eq!(
                delivery["recipient"],
                json!(user_email(if regular { &matching } else { &broad }))
            );
            assert_eq!(delivery["locale"], if regular { "en" } else { "de" });
            assert_eq!(
                delivery["offer"],
                json!({
                    "id": draft,
                    "title": title,
                    "description": description,
                    "internal": false,
                    "period": draft_period,
                    "quote": {
                        "total_amount": if regular { "30.00" } else { "60.00" },
                        "currency": "AUD",
                    },
                })
            );
            assert_eq!(finish_email(&db, lease).await?, true);
        }

        let deliveries = email_queue(&db, &draft).await?;
        assert_eq!(
            deliveries
                .iter()
                .filter(|row| row["state"] == "accepted")
                .count(),
            2,
            "{}",
            Value::Array(deliveries.clone())
        );
        assert_eq!(
            db.actor(
                &broad,
                "select count(*) from public.notifications where kind='course_offer_published'"
            )
            .await?,
            "1"
        );
        db.sql(&format!(
            "update public.jobs set description='Edited' where id={};",
            q(&draft)
        ))
        .await?;
        publish_job(&db, &draft).await?;
        db.sql(&format!(
            "update public.jobs set status='draft' where id={};",
            q(&draft)
        ))
        .await?;
        publish_job(&db, &draft).await?;
        assert_eq!(rich_users(&db, &draft).await?, expected_rich);
        assert_eq!(
            email_queue(&db, &draft)
                .await?
                .into_iter()
                .filter(|row| row["kind"] == "course_offer_published")
                .count(),
            2
        );
        println!(
            "PASS publication, broad consented audience, per-recipient quote and no duplicate matching email"
        );

        db.sql("delete from private.notification_email_outbox;")
            .await?;
        let partial = create_job(
            &db,
            &company,
            &topic,
            title,
            description,
            CreateJobOptions {
                status: "published",
                partial: true,
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(rich_users(&db, &partial).await?, Vec::<String>::new());

        let restricted = create_job(
            &db,
            &company,
            &topic,
            title,
            description,
            CreateJobOptions {
                status: "published",
                restricted: true,
                ..Default::default()
            },
        )
        .await?;
        let internal = create_job(
            &db,
            &company,
            &topic,
            title,
            description,
            CreateJobOptions {
                status: "published",
                internal: true,
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(rich_users(&db, &restricted).await?, vec![broad.clone()]);
        assert_eq!(rich_users(&db, &internal).await?, vec![broad.clone()]);

        let restricted_push_rows = push_queue(&db, &restricted).await?;
        let restricted_device = restricted_push_rows
            .iter()
            .find(|row| row["kind"] == "course_offer_published")
            .cloned();
        assert_eq!(
            restricted_device.as_ref().and_then(|d| d["user"].as_str()),
            Some(broad.as_str())
        );
        let restricted_device_id = restricted_device
            .as_ref()
            .and_then(|d| d["id"].as_str())
            .expect("restricted device id")
            .to_owned();
        let restricted_push = service(&db, "lease_notification_push", &["100".to_owned()])
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("lease_notification_push not array"))?
            .iter()
            .find(|row| row["id"].as_str() == Some(restricted_device_id.as_str()))
            .cloned()
            .expect("expected restricted push lease");

        let internal_outbox = db
            .sql(&format!(
                "select o.id from private.notification_email_outbox o
      join public.notifications n on n.id=o.notification_id
      where n.kind='course_offer_published' and n.resource_id={};",
                q(&internal)
            ))
            .await?;
        let private_leases = service(&db, "lease_notification_emails", &["20".to_owned()])
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("lease_notification_emails not array"))?
            .clone();
        let internal_lease = private_leases
            .iter()
            .find(|row| row["id"].as_str() == Some(internal_outbox.as_str()))
            .expect("internal lease present");
        let internal_delivery = prepare_email(&db, internal_lease).await?;
        assert_eq!(internal_delivery["recipient"], json!(user_email(&broad)));
        assert_eq!(
            internal_delivery["offer"],
            json!({
                "id": internal,
                "title": title,
                "description": description,
                "internal": true,
                "period": job_period(&db, &internal).await?,
                "quote": null,
            })
        );
        assert_eq!(finish_email(&db, internal_lease).await?, true);

        db.sql(&format!(
            "delete from private.company_lecturers where organisation_id={} and lecturer_id={};",
            q(&company),
            q(&broad)
        ))
        .await?;
        assert!(prepare_push(&db, &restricted_push).await?.is_null());
        assert_eq!(
            push_queue(&db, &restricted)
                .await?
                .iter()
                .find(|row| row["id"].as_str() == Some(restricted_device_id.as_str()))
                .and_then(|row| row["state"].as_str()),
            Some("suppressed")
        );
        for lease in private_leases
            .iter()
            .filter(|row| row["id"].as_str() != Some(internal_outbox.as_str()))
        {
            prepare_email(&db, lease).await?;
        }
        assert_eq!(
            email_queue(&db, &restricted)
                .await?
                .iter()
                .find(|row| row["kind"] == "course_offer_published")
                .and_then(|row| row["state"].as_str()),
            Some("suppressed")
        );
        println!(
            "PASS complete schedule required; company-only scope and roster removal checked at send time"
        );

        db.sql("delete from private.notification_email_outbox;")
            .await?;
        let deferred = create_job(
            &db,
            &company,
            &topic,
            title,
            description,
            CreateJobOptions {
                status: "published",
                ..Default::default()
            },
        )
        .await?;
        let current_leases = service(&db, "lease_notification_emails", &["20".to_owned()])
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("lease_notification_emails not array"))?
            .clone();
        db.sql(&format!(
            "update private.delivery_preferences set quiet_start='00:00',quiet_end='23:59',
      time_zone=case when (now() at time zone 'UTC')::time < '12:00' then 'UTC' else 'Etc/GMT+12' end
      where user_id={};
      update private.notification_preferences set job_updates=false where user_id={};",
            q(&broad),
            q(&matching),
        ))
        .await?;
        for lease in &current_leases {
            assert!(prepare_email(&db, lease).await?.is_null());
        }
        let rich: Vec<Value> = email_queue(&db, &deferred)
            .await?
            .into_iter()
            .filter(|row| row["kind"] == "course_offer_published")
            .collect();
        assert_eq!(
            rich.iter()
                .find(|row| row["user"].as_str() == Some(broad.as_str()))
                .and_then(|row| row["state"].as_str()),
            Some("pending")
        );
        assert_eq!(
            rich.iter()
                .find(|row| row["user"].as_str() == Some(matching.as_str()))
                .and_then(|row| row["state"].as_str()),
            Some("suppressed")
        );
        db.sql(&format!(
            "update private.delivery_preferences set quiet_start=null,quiet_end=null where user_id={};
      update private.notification_email_outbox set available_at=now() where state='pending';
      update public.jobs set status='archived' where id={};",
            q(&broad),
            q(&deferred),
        ))
        .await?;
        let remaining_leases = service(&db, "lease_notification_emails", &["20".to_owned()])
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("lease_notification_emails not array"))?
            .clone();
        for lease in &remaining_leases {
            assert!(prepare_email(&db, lease).await?.is_null());
        }
        assert!(
            email_queue(&db, &deferred)
                .await?
                .iter()
                .all(|row| row["state"] == "suppressed")
        );
        println!(
            "PASS quiet hours, changed preferences and archived offer suppress or defer delivery"
        );

        let get_channels = |id: &str| {
            let db = db.clone();
            let id = id.to_owned();
            async move {
                let res = db
                    .actor_json(&id, "select public.notification_channel_preferences()")
                    .await?;
                Ok::<Value, QaError>(res["channels"].clone())
            }
        };
        let save_channels = |id: &str, channels: &Value, ver: i64| {
            let db = db.clone();
            let id = id.to_owned();
            let channels_str = channels.to_string();
            async move {
                db.actor(
                    &id,
                    &format!(
                        "select public.save_notification_channel_preferences({}::jsonb,{ver})",
                        q(&channels_str)
                    ),
                )
                .await
            }
        };

        let mut broad_channels = get_channels(&broad).await?;
        broad_channels["email"]["job_updates"] = json!(false);
        save_channels(&broad, &broad_channels, 0).await?;
        let device_only = create_job(
            &db,
            &company,
            &topic,
            title,
            description,
            CreateJobOptions {
                status: "published",
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(rich_users(&db, &device_only).await?, Vec::<String>::new());
        assert_eq!(
            push_queue(&db, &device_only)
                .await?
                .iter()
                .find(|row| row["user"].as_str() == Some(broad.as_str())
                    && row["kind"] == "course_offer_published")
                .and_then(|row| row["state"].as_str()),
            Some("pending")
        );
        let broad_inbox = db
            .actor_json(&broad, "select public.notification_inbox()")
            .await?;
        assert!(
            broad_inbox["items"]
                .as_array()
                .expect("broad inbox items")
                .iter()
                .any(|item| item["kind"] == "course_offer_published"
                    && item["href"].as_str() == Some(format!("/jobs/{device_only}").as_str()))
        );

        broad_channels["email"]["job_updates"] = json!(true);
        broad_channels["push"]["job_updates"] = json!(false);
        save_channels(&broad, &broad_channels, 1).await?;
        let email_only = create_job(
            &db,
            &company,
            &topic,
            title,
            description,
            CreateJobOptions {
                status: "published",
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(rich_users(&db, &email_only).await?, vec![broad.clone()]);
        assert!(
            !push_queue(&db, &email_only)
                .await?
                .iter()
                .any(|row| row["user"].as_str() == Some(broad.as_str()))
        );
        assert_eq!(rich_users(&db, &device_only).await?, Vec::<String>::new());
        println!(
            "PASS first publication honors independent channel choices without replay or inbox loss"
        );

        Ok(())
    })
    .await
    .expect("db_course_offer_mail failed");
}
