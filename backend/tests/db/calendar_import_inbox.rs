//! Ported from `scripts/calendar-import-inbox-db-tests.mjs`.
//! Real database checks for atomic private imports and current-authority finance inbox links.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn call_import(db: &TestDatabase, who: &str, events: &Value) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.import_my_calendar({}::jsonb)",
            q(&events.to_string())
        ),
    )
    .await
}

async fn call_service(db: &TestDatabase, call: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin;set local role service_role;\n          select coalesce(to_jsonb(public.{call}), 'null'::jsonb);commit;"
    ))
    .await
}

#[tokio::test]
async fn db_calendar_import_inbox() {
    if !qa::require_portal_test_mode("db_calendar_import_inbox") {
        return;
    }

    with_default_test_database("calendar_import_inbox", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let inactive = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({owner},'import-owner@example.invalid',now()),({peer},'import-peer@example.invalid',now()),({inactive},'inactive-import@example.invalid',now());insert into public.user_roles(user_id,role) values({owner},'lecturer'),({peer},'lecturer'),({inactive},'lecturer');update public.profiles set active=false where id={inactive}",
            owner = q(&owner),
            peer = q(&peer),
            inactive = q(&inactive),
        ))
        .await?;

        let appointment = json!({
            "uid": "fictional-stable-import\n2040-01-02T09:00:00Z",
            "title": "Fictional imported appointment",
            "description": "Private details",
            "starts_at": "2040-01-02T09:00:00Z",
            "ends_at": "2040-01-02T10:00:00Z",
            "time_zone": "Europe/Berlin",
        });

        let first: Value = serde_json::from_str(
            &call_import(&db, &owner, &json!([appointment.clone()])).await?,
        )?;
        let retried: Value = serde_json::from_str(
            &call_import(&db, &owner, &json!([appointment.clone()])).await?,
        )?;
        assert_lms_response("import_my_calendar", &first)?;
        assert_lms_response("import_my_calendar", &retried)?;
        assert_eq!(first, json!({ "created": 1, "skipped": 0 }));
        assert_eq!(retried, json!({ "created": 0, "skipped": 1 }));
        assert_eq!(
            db.actor(&peer, "select count(*) from public.personal_events")
                .await?,
            "0"
        );
        let peer_import: Value = serde_json::from_str(
            &call_import(&db, &peer, &json!([appointment.clone()])).await?,
        )?;
        assert_eq!(peer_import, json!({ "created": 1, "skipped": 0 }));
        assert_eq!(
            db.sql("select count(*) from public.personal_events").await?,
            "2"
        );
        println!("PASS import identities are idempotent and private per authenticated owner");

        let err = call_import(&db, &inactive, &json!([appointment.clone()]))
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");
        let err = call_import(&db, &owner, &Value::Null).await.unwrap_err();
        assert!(err.matches("22023"), "{err}");

        let mut infinite = appointment.clone();
        infinite["uid"] = json!("infinite");
        infinite["ends_at"] = json!("infinity");
        let err = call_import(&db, &owner, &json!([infinite]))
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");

        let before = db.sql("select count(*) from public.personal_events").await?;
        let mut rollback_first = appointment.clone();
        rollback_first["uid"] = json!("rollback-first");
        let mut invalid_second = appointment.clone();
        invalid_second["uid"] = json!("invalid-second");
        invalid_second["ends_at"] = json!("2039-01-01T00:00:00Z");
        let err = call_import(&db, &owner, &json!([rollback_first, invalid_second]))
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            db.sql("select count(*) from public.personal_events").await?,
            before
        );
        println!(
            "PASS inactive/invalid batches denied and a failed import rolls back every event"
        );

        let mut batch: Vec<Value> = (0..500)
            .map(|index| {
                let mut event = appointment.clone();
                event["uid"] = json!(format!("fictional-batch-{index}"));
                event["time_zone"] = json!(if index % 2 != 0 {
                    "Etc/UTC"
                } else {
                    "Australia/Brisbane"
                });
                event
            })
            .collect();
        batch[499] = batch[0].clone();
        batch[499]["title"] = json!("Fictional later duplicate");
        let batch_val = Value::Array(batch.clone());

        let batch_first: Value = serde_json::from_str(&call_import(&db, &owner, &batch_val).await?)?;
        assert_eq!(batch_first, json!({ "created": 499, "skipped": 1 }));
        let batch_retry: Value = serde_json::from_str(&call_import(&db, &owner, &batch_val).await?)?;
        assert_eq!(batch_retry, json!({ "created": 0, "skipped": 500 }));
        assert_eq!(
            db.sql(
                "select count(*) from public.personal_events where title='Fictional later duplicate'",
            )
            .await?,
            "0"
        );

        let mut unknown_zone = batch[0].clone();
        unknown_zone["time_zone"] = json!("Unknown/Zone");
        let err = call_import(&db, &owner, &json!([unknown_zone]))
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");

        let mut valid_first = batch[0].clone();
        valid_first["uid"] = json!("valid-first-event");
        let mut invalid_zone = batch[1].clone();
        invalid_zone["uid"] = json!("invalid-time-zone");
        invalid_zone["time_zone"] = json!("Unknown/Zone");
        let err = call_import(&db, &owner, &json!([valid_first, invalid_zone]))
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            db.sql("select count(*) from public.personal_events").await?,
            "501"
        );
        println!(
            "PASS maximum batch keeps first duplicate and validates all IANA zones before writing"
        );

        let err = db
            .actor(
                &owner,
                "insert into public.personal_events(title,starts_at,ends_at,time_zone) values\n      ('Fictional direct first','2042-01-01 09:00Z','2042-01-01 10:00Z','Etc/UTC'),\n      ('Fictional direct second','2042-01-01 10:00Z','2042-01-01 11:00Z','Unknown/Zone')",
            )
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            db.sql("select count(*) from public.personal_events").await?,
            "501"
        );
        db.actor(
            &owner,
            "update public.personal_events set time_zone='Etc/UTC' where time_zone='Europe/Berlin'",
        )
        .await?;
        let err = db
            .actor(
                &owner,
                "update public.personal_events set time_zone='Unknown/Zone'",
            )
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            db.sql("select count(*) from public.personal_events where time_zone='Unknown/Zone'")
                .await?,
            "0"
        );
        println!("PASS ordinary calendar INSERT and UPDATE retain atomic IANA validation");

        let job = random_uuid();
        let claim = random_uuid();
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({job},'Fictional reserved job','Fictional company','online','filled',100,100,'EUR','fixed_total','Fictional');insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version) values({claim},{job},{owner},{idem},100,100,'EUR','fixed_total','Fictional',1);insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at) values({claim},{owner},'2041-01-01 09:00Z','2041-01-01 10:00Z')",
            job = q(&job),
            claim = q(&claim),
            owner = q(&owner),
            idem = q(&random_uuid()),
        ))
        .await?;
        let mut conflict = appointment;
        conflict["uid"] = json!("assignment-conflict");
        conflict["starts_at"] = json!("2041-01-01T09:00:00Z");
        conflict["ends_at"] = json!("2041-01-01T10:00:00Z");
        let err = call_import(&db, &owner, &json!([conflict]))
            .await
            .unwrap_err();
        assert!(err.matches("23P01"), "{err}");
        println!("PASS confirmed assignment overlap prevents import");

        let reserved = db
            .actor_json(
                &owner,
                &format!(
                    "select public.reserve_document('Fictional invoice.pdf','application/pdf',100,'personal','invoice',null,null,{},null,null)",
                    q(&random_uuid())
                ),
            )
            .await?;
        let version_id = reserved["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("reserved missing version_id"))?;
        let document_id = reserved["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("reserved missing document_id"))?;
        let invoice = random_uuid();

        db.sql(&format!(
            "update private.delivery_preferences set email_enabled=true where user_id in ({owner},{peer});\n      update private.push_configuration set enabled=true;\n      insert into private.push_subscriptions(user_id,endpoint,p256dh,auth_secret,device_token,label)\n      select id,'https://fcm.googleapis.com/' || id::text,'fixture','fixture',gen_random_uuid(),'Fictional device'\n      from public.profiles where id in ({owner},{peer});",
            owner = q(&owner),
            peer = q(&peer),
        ))
        .await?;
        db.sql(&format!(
            "update public.document_versions set status='clean',sha256=repeat('b',64) where id={ver};update public.documents set status='clean' where id={doc};insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,status,client_id) values({inv},{owner},'Fictional-ICS-test',current_date,current_date+30,'EUR',100,{ver},'submitted',{cid});update public.invoices set status='approved' where id={inv}",
            ver = q(version_id),
            doc = q(document_id),
            inv = q(&invoice),
            owner = q(&owner),
            cid = q(&random_uuid()),
        ))
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={} and user_id={} and kind in('invoice_submitted','invoice_approved')",
                q(&invoice),
                q(&owner),
            ))
            .await?,
            "2"
        );

        let own = db
            .actor_json(&owner, "select public.notification_inbox()")
            .await?;
        let expected_href = format!("/finance?invoice={invoice}");
        let own_items = own["items"]
            .as_array()
            .ok_or_else(|| QaError::new("own inbox items must be array"))?;
        assert!(
            own_items.iter().any(|item| {
                item["kind"] == "invoice_approved"
                    && item["href"] == expected_href
                    && item["title"] == "Fictional-ICS-test"
            }),
            "expected invoice_approved item in own inbox"
        );

        db.sql(&format!(
            "insert into public.notifications(user_id,kind,resource_id) values({},'invoice_approved',{})",
            q(&peer),
            q(&invoice),
        ))
        .await?;
        let foreign = db
            .actor_json(&peer, "select public.notification_inbox()")
            .await?;
        let hidden = foreign["items"]
            .as_array()
            .ok_or_else(|| QaError::new("foreign inbox items must be array"))?
            .iter()
            .find(|item| item["kind"] == "invoice_approved")
            .ok_or_else(|| QaError::new("expected hidden invoice_approved item"))?;
        assert_eq!(hidden["href"], Value::Null);
        assert_eq!(hidden["title"], "");

        // Both transports resolve the resource against the current invoice owner.
        for (table, lease, prepare) in [
            ("email", "lease_notification_emails", "prepare_notification_email"),
            ("push", "lease_notification_push", "prepare_notification_push"),
        ] {
            let approved = db
                .sql_json(&format!(
                    "select jsonb_object_agg(notice.user_id, delivery.id)\n          from private.notification_{table}_outbox delivery\n          join public.notifications notice on notice.id=delivery.notification_id\n          where notice.resource_id={} and notice.kind='invoice_approved';",
                    q(&invoice),
                ))
                .await?;
            let leases = call_service(&db, &format!("{lease}(20)")).await?;
            let lease_list = leases
                .as_array()
                .ok_or_else(|| QaError::new("leases must be array"))?;
            for user in [&owner, &peer] {
                let target_id = approved[user.as_str()]
                    .as_str()
                    .ok_or_else(|| QaError::new(format!("missing approved delivery for {user}")))?;
                let entry = lease_list
                    .iter()
                    .find(|item| item["id"].as_str() == Some(target_id))
                    .ok_or_else(|| QaError::new(format!("missing lease entry for {user}")))?;
                let entry_id = entry["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("lease entry missing id"))?;
                let lease_token = entry["lease_token"]
                    .as_str()
                    .ok_or_else(|| QaError::new("lease entry missing lease_token"))?;
                let message =
                    call_service(&db, &format!("{prepare}({},{})", q(entry_id), q(lease_token)))
                        .await?;
                if user.as_str() == peer.as_str() {
                    assert_eq!(message, Value::Null);
                } else {
                    assert!(!message.is_null(), "expected prepared {table} message");
                    assert!(
                        !serde_json::to_string(&message)?.contains("Fictional-ICS-test"),
                        "prepared {table} message must not leak invoice number"
                    );
                    if table == "email" {
                        assert_eq!(message["recipient"], "import-owner@example.invalid");
                    }
                }
            }
        }

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&owner)
        ))
        .await?;
        let err = db
            .actor(&owner, "select public.notification_inbox()")
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");

        println!(
            "PASS finance activity stays in own inbox and current resource permissions govern title/link"
        );
        Ok(())
    })
    .await
    .expect("db_calendar_import_inbox failed");
}
