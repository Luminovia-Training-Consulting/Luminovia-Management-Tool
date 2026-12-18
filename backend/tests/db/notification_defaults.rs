//! Ported from `scripts/notification-defaults-db-tests.mjs`.
//! Upgrade and delivery regressions for default mail and scoped calendar and finance notifications.

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    db::{TestDatabase, TestDatabaseOptions, q, with_test_database},
    util::{random_uuid, read_migration_text},
};

fn json_arg(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

async fn own(db: &TestDatabase, id: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(id, &format!("select to_jsonb(public.{expression})"))
        .await
}

async fn service(db: &TestDatabase, expression: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin;set local role service_role;select coalesce(to_jsonb(public.{expression}),'null'::jsonb);commit;"
    ))
    .await
}

async fn delivery(db: &TestDatabase, id: &str) -> Result<Value, QaError> {
    own(db, id, "delivery_preferences()").await
}

async fn prefs(db: &TestDatabase, id: &str) -> Result<Value, QaError> {
    own(db, id, "notification_preferences()").await
}

async fn save_prefs(db: &TestDatabase, id: &str, selection: &Value) -> Result<Value, QaError> {
    let version = prefs(db, id).await?["version"]
        .as_i64()
        .ok_or_else(|| QaError::new("notification_preferences missing version"))?;
    own(
        db,
        id,
        &format!(
            "save_notification_preferences({},{version})",
            json_arg(selection)
        ),
    )
    .await
}

async fn inbox(db: &TestDatabase, id: &str, kind: &str) -> Result<Vec<Value>, QaError> {
    let items = own(db, id, "notification_inbox()").await?;
    Ok(items["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox items missing"))?
        .iter()
        .filter(|item| item["kind"] == kind)
        .cloned()
        .collect())
}

async fn queued(
    db: &TestDatabase,
    channel: &str,
    kind: &str,
    resource: &str,
) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select coalesce(jsonb_agg(jsonb_build_object('user', n.user_id, 'state', d.state, 'id', d.id)\n\
             order by n.user_id),'[]')\n\
         from private.notification_{channel}_outbox d\n\
         join public.notifications n on n.id = d.notification_id\n\
         where n.kind = {} and n.resource_id = {}",
        q(kind),
        q(resource),
    ))
    .await
}

fn prepare_call(channel: &str, lease: &Value) -> Result<String, QaError> {
    let id = lease["id"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing id"))?;
    let token = lease["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing lease_token"))?;
    Ok(format!(
        "prepare_notification_{channel}({},{})",
        q(id),
        q(token)
    ))
}

async fn prepare(db: &TestDatabase, channel: &str, lease: &Value) -> Result<Value, QaError> {
    service(db, &prepare_call(channel, lease)?).await
}

async fn review_preparation(
    db: &TestDatabase,
    channel: &str,
    lease: &Value,
) -> Result<Value, QaError> {
    let call = prepare_call(channel, lease)?;
    db.sql_json(&format!(
        "begin;set local role service_role;select public.{call};rollback;"
    ))
    .await
}

#[tokio::test]
async fn db_notification_defaults() {
    if !qa::require_portal_test_mode("db_notification_defaults") {
        return;
    }

    with_test_database(
        "notification_defaults",
        TestDatabaseOptions::migrations_through("20261128124000"),
        |db| async move {
            let lecturer = random_uuid();
            let company = random_uuid();
            let manager = random_uuid();
            let opted_out = random_uuid();
            let unconfirmed = random_uuid();
            let event = random_uuid();
            let invoice = random_uuid();
            let file = random_uuid();
            let version = random_uuid();
            let historical = random_uuid();
            let fresh = random_uuid();
            let participant = random_uuid();

            let roles = [
                (&lecturer, "lecturer"),
                (&company, "client"),
                (&manager, "management"),
                (&opted_out, "admin"),
                (&unconfirmed, "lecturer"),
                (&participant, "participant"),
            ];

            let user_values = roles
                .iter()
                .map(|(id, _)| {
                    let email = format!("{id}@example.invalid");
                    let confirmed = if **id == unconfirmed { "null" } else { "now()" };
                    format!("({},{},{confirmed})", q(id), q(&email))
                })
                .collect::<Vec<_>>()
                .join(",");
            let role_values = roles
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values\n\
                     {user_values};\n\
                 insert into public.user_roles(user_id,role) values\n\
                     {role_values};\n\
                 insert into public.notifications(user_id,kind,resource_id)\n\
                     values ({},'claim_cancelled',{});",
                q(&lecturer),
                q(&historical),
            ))
            .await?;

            assert_eq!(delivery(&db, &lecturer).await?["email_enabled"], false);
            assert_eq!(delivery(&db, &opted_out).await?["version"], 1);
            own(
                &db,
                &opted_out,
                &format!(
                    "save_delivery_preferences({},1)",
                    json_arg(&json!({
                        "email_enabled": false,
                        "quiet_start": "22:00",
                        "quiet_end": "07:00",
                        "time_zone": "Europe/Berlin",
                    })),
                ),
            )
            .await?;

            let migration =
                read_migration_text("20261128124100_notification_defaults_and_scoped_delivery.sql")?;
            db.sql(migration).await?;
            assert_eq!(delivery(&db, &lecturer).await?["email_enabled"], true);

            let fresh_email = format!("{fresh}@example.invalid");
            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values ({},{},now());\n\
                 insert into public.user_roles(user_id,role) values ({},'lecturer');",
                q(&fresh),
                q(&fresh_email),
                q(&fresh),
            ))
            .await?;
            assert_eq!(delivery(&db, &fresh).await?["email_enabled"], true);
            assert_eq!(
                db.sql(&format!(
                    "select private.notification_email_selected(user_id, email_enabled, version)\n\
                     from private.delivery_preferences where user_id = {};",
                    q(&participant),
                ))
                .await?,
                "f"
            );
            assert_eq!(
                delivery(&db, &opted_out).await?,
                json!({
                    "email_enabled": false,
                    "quiet_start": "22:00",
                    "quiet_end": "07:00",
                    "time_zone": "Europe/Berlin",
                    "version": 2,
                })
            );
            assert_eq!(
                queued(&db, "email", "claim_cancelled", &historical).await?,
                json!([])
            );
            assert_eq!(
                prefs(&db, &lecturer).await?,
                json!({
                    "chat": true,
                    "forum": true,
                    "job_updates": true,
                    "reminders": true,
                    "events": true,
                    "invoices": true,
                    "version": 1,
                })
            );
            save_prefs(
                &db,
                &lecturer,
                &json!({
                    "chat": true,
                    "forum": true,
                    "job_updates": true,
                    "reminders": true,
                    "events": false,
                    "invoices": false,
                }),
            )
            .await?;
            assert_eq!(
                save_prefs(
                    &db,
                    &lecturer,
                    &json!({
                        "chat": false,
                        "forum": true,
                        "job_updates": true,
                        "reminders": true,
                    }),
                )
                .await?,
                json!({
                    "chat": false,
                    "forum": true,
                    "job_updates": true,
                    "reminders": true,
                    "events": false,
                    "invoices": false,
                    "version": 3,
                })
            );
            save_prefs(
                &db,
                &lecturer,
                &json!({
                    "chat": true,
                    "forum": true,
                    "job_updates": true,
                    "reminders": true,
                    "events": true,
                    "invoices": true,
                }),
            )
            .await?;

            db.sql(&format!(
                "update private.push_configuration set enabled = true;\n\
                 insert into private.push_subscriptions(user_id,endpoint,p256dh,auth_secret,device_token,label)\n\
                 select profile.id,'https://fcm.googleapis.com/fixture/' || profile.id,'fixture','fixture',gen_random_uuid(),'Fictional device'\n\
                 from public.profiles profile where id in ({},{});\n\
                 insert into public.global_events(id,title,starts_at,ends_at,published)\n\
                 values ({},'Fictional private invitation',now() + interval '1 day',now() + interval '2 days',true);",
                q(&manager),
                q(&lecturer),
                q(&event),
            ))
            .await?;

            let lecturer_code = db
                .sql(&format!(
                    "select luminovia_user_id from public.profiles where id = {}",
                    q(&lecturer),
                ))
                .await?;
            let unconfirmed_code = db
                .sql(&format!(
                    "select luminovia_user_id from public.profiles where id = {}",
                    q(&unconfirmed),
                ))
                .await?;

            assert_eq!(
                own(
                    &db,
                    &manager,
                    &format!(
                        "set_calendar_invitation({},1,{},true,0)",
                        q(&event),
                        q(&lecturer_code),
                    ),
                )
                .await?,
                true
            );
            assert_eq!(
                own(
                    &db,
                    &manager,
                    &format!(
                        "set_calendar_invitation({},1,{},true,0)",
                        q(&event),
                        q(&unconfirmed_code),
                    ),
                )
                .await?,
                true
            );
            assert_eq!(inbox(&db, &lecturer, "calendar_invitation").await?.len(), 1);
            assert_eq!(inbox(&db, &company, "calendar_invitation").await?.len(), 0);
            for channel in ["email", "push"] {
                let rows = queued(&db, channel, "calendar_invitation", &event).await?;
                let users: Vec<String> = rows
                    .as_array()
                    .expect("queued array")
                    .iter()
                    .map(|row| row["user"].as_str().expect("user").to_owned())
                    .collect();
                assert_eq!(users, vec![lecturer.clone()]);
            }

            let invitation_mail = service(&db, "lease_notification_emails(20)").await?[0].clone();
            let invitation_push = service(&db, "lease_notification_push(20)").await?[0].clone();
            let invitation = review_preparation(&db, "email", &invitation_mail).await?;
            assert_eq!(invitation["recipient"], format!("{lecturer}@example.invalid"));
            assert_eq!(invitation["kind"], "calendar_invitation");
            assert!(
                !invitation
                    .as_object()
                    .expect("invitation object")
                    .contains_key("title")
            );
            let push_prep = review_preparation(&db, "push", &invitation_push).await?;
            assert!(is_truthy(&push_prep["subscription"]));

            own(
                &db,
                &manager,
                &format!(
                    "set_calendar_invitation({},1,{},false,1)",
                    q(&event),
                    q(&lecturer_code),
                ),
            )
            .await?;
            assert_eq!(prepare(&db, "email", &invitation_mail).await?, Value::Null);
            assert_eq!(prepare(&db, "push", &invitation_push).await?, Value::Null);

            let obj_path = format!("{lecturer}/{file}/{version}");
            let sha = "c".repeat(64);
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n\
                 values ({},{},{},'personal','invoice','Fictional.pdf','application/pdf',100,'clean',gen_random_uuid());\n\
                 insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)\n\
                 values ({},{},{},gen_random_uuid(),1,{},\n\
                     'Fictional.pdf','application/pdf',100,{},'clean');\n\
                 insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id)\n\
                 values ({},{},'Fictional confidential number',current_date,current_date + 30,'EUR',100,{},gen_random_uuid());",
                q(&file),
                q(&lecturer),
                q(&lecturer),
                q(&version),
                q(&file),
                q(&lecturer),
                q(&obj_path),
                q(&sha),
                q(&invoice),
                q(&lecturer),
                q(&version),
            ))
            .await?;

            let staff_inbox = inbox(&db, &manager, "invoice_received_for_review").await?;
            let staff_receipt = staff_inbox.first().expect("staff_receipt");
            assert_eq!(staff_receipt["href"], "/finance");
            assert_eq!(staff_receipt["title"], "");
            assert_eq!(
                inbox(&db, &company, "invoice_received_for_review")
                    .await?
                    .len(),
                0
            );
            assert_eq!(inbox(&db, &lecturer, "invoice_submitted").await?.len(), 1);

            let staff_emails = queued(&db, "email", "invoice_received_for_review", &invoice).await?;
            let staff_pushes = queued(&db, "push", "invoice_received_for_review", &invoice).await?;
            let staff_email = &staff_emails[0];
            let staff_push = &staff_pushes[0];
            assert_eq!(staff_email["user"], manager);
            assert_eq!(staff_push["user"], manager);
            assert_eq!(staff_emails.as_array().expect("staff_emails").len(), 1);

            let mail_leases = service(&db, "lease_notification_emails(20)").await?;
            let push_leases = service(&db, "lease_notification_push(20)").await?;
            let finance_mail_lease = mail_leases
                .as_array()
                .expect("mail_leases")
                .iter()
                .find(|lease| lease["id"] == staff_email["id"])
                .expect("finance_mail_lease");
            let finance_push_lease = push_leases
                .as_array()
                .expect("push_leases")
                .iter()
                .find(|lease| lease["id"] == staff_push["id"])
                .expect("finance_push_lease");

            let finance_mail = review_preparation(&db, "email", finance_mail_lease).await?;
            assert_eq!(finance_mail["kind"], "invoice_received_for_review");
            assert_eq!(finance_mail["recipient"], format!("{manager}@example.invalid"));
            assert!(
                !finance_mail
                    .as_object()
                    .expect("finance_mail object")
                    .contains_key("title")
            );
            let finance_push_prep = review_preparation(&db, "push", finance_push_lease).await?;
            assert!(is_truthy(&finance_push_prep["subscription"]));

            db.sql(&format!(
                "delete from public.user_roles where user_id = {} and role = 'management'",
                q(&manager),
            ))
            .await?;
            assert_eq!(prepare(&db, "email", finance_mail_lease).await?, Value::Null);
            assert_eq!(prepare(&db, "push", finance_push_lease).await?, Value::Null);

            println!(
                "PASS Notification default upgrade, legacy preferences, confirmed recipients, calendar withdrawal and finance role revocation."
            );
            Ok(())
        },
    )
    .await
    .expect("db_notification_defaults failed");
}
