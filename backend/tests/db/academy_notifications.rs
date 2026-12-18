//! Ported from `scripts/academy-notifications-db-tests.mjs`.
//! Verifies Academy course notification inbox, outbox leases, quiet hours, and revocation across both editions.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{random_uuid, sha256_hex};

async fn request_rpc(
    db: &TestDatabase,
    who: &str,
    endpoint: &str,
    args: &str,
    method: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "set local request.path={};
      set local request.method={}; select public.require_portal_access();
      select public.{endpoint}({args});",
            q(&format!("/rpc/{endpoint}")),
            q(method),
        ),
    )
    .await
}

async fn load_inbox(db: &TestDatabase, who: &str, args: &str) -> Result<Value, QaError> {
    let raw = request_rpc(db, who, "notification_inbox", args, "POST").await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn mark_notifications(
    db: &TestDatabase,
    who: &str,
    ids: &[&str],
    read: bool,
) -> Result<String, QaError> {
    let arr = ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
    request_rpc(
        db,
        who,
        "mark_notifications",
        &format!("array[{arr}]::uuid[],null,{read}"),
        "POST",
    )
    .await
}

async fn deliver_rpc(
    db: &TestDatabase,
    name: &str,
    args: &str,
    method: &str,
) -> Result<Value, QaError> {
    let raw = db
        .sql(&format!(
            "begin;set local role service_role;
        set local request.jwt.claims='{{\"role\":\"service_role\"}}';
        set local request.path={};
        set local request.method={};
        select public.require_portal_access();
        select coalesce(to_jsonb(public.{name}({args})),'null'::jsonb);commit;",
            q(&format!("/rpc/{name}")),
            q(method),
        ))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn assert_err_matches(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

fn lease_args(item: &Value) -> Result<String, QaError> {
    let id = item["id"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing id"))?;
    let token = item["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing lease_token"))?;
    Ok(format!("{},{}", q(id), q(token)))
}

async fn save_email(
    db: &TestDatabase,
    learner: &str,
    enabled: bool,
    quiet_start: Option<&str>,
    quiet_end: Option<&str>,
) -> Result<Value, QaError> {
    let prefs_raw = request_rpc(db, learner, "delivery_preferences", "", "POST").await?;
    let preferences: Value = serde_json::from_str(&prefs_raw)?;
    let version = preferences["version"]
        .as_i64()
        .ok_or_else(|| QaError::new("delivery_preferences missing version"))?;
    let payload = json!({
        "email_enabled": enabled,
        "quiet_start": quiet_start,
        "quiet_end": quiet_end,
        "time_zone": "UTC",
    });
    let updated_raw = request_rpc(
        db,
        learner,
        "save_delivery_preferences",
        &format!("{},{version}", q(&payload.to_string())),
        "POST",
    )
    .await?;
    let updated: Value = serde_json::from_str(&updated_raw)?;
    ContractValidator::academy().validate_rpc_response(
        "save_delivery_preferences",
        200,
        &updated,
    )?;
    if let (Some(qs), Some(qe)) = (
        updated["quiet_start"].as_str(),
        updated["quiet_end"].as_str(),
    ) {
        assert_ne!(qs, qe, "quiet_start and quiet_end must differ");
    }
    Ok(updated)
}

#[tokio::test]
async fn db_academy_notifications() {
    if !require_portal_test_mode("db_academy_notifications") {
        return;
    }

    for edition in ["customer-managed", "customer-self-hosted"] {
        with_default_test_database("academy_notifications", |db| async move {
            let installation = random_uuid();
            let org = random_uuid();
            let template = random_uuid();
            let course = random_uuid();
            let session = random_uuid();
            let manager = random_uuid();
            let teacher = random_uuid();
            let learner = random_uuid();
            let peer = random_uuid();

            let key = AcademyKeyPair::generate()?;
            let now = now_ms();
            let time = |days: i64| format_utc_millis(now + days * 86_400_000);
            let terms = AcademyTerms {
                installation_id: installation.clone(),
                edition: edition.to_owned(),
                release_commit: "ab".repeat(20),
                issued_at: time(-7)?,
                starts_at: time(-6)?,
                expires_at: time(3)?,
                grace_until: time(4)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 20,
                    storage_bytes: 2_000_000,
                    api_requests_per_minute: 60,
                },
            };

            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: sign_academy_licence(&terms, &key.signing_key)?,
                    public_key: key.verifying_key,
                    expected: AcademyExpected::from(&terms),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;

            let configure = |active: bool| {
                let db = db.clone();
                let installation = installation.clone();
                let release_commit = terms.release_commit.clone();
                async move {
                    db.sql(&format!(
                        "select private.configure_academy_course_access({},{},{active})",
                        q(&installation),
                        q(&release_commit),
                    ))
                    .await
                }
            };
            configure(true).await?;

            let accounts = [
                (&manager, "admin"),
                (&teacher, "lecturer"),
                (&learner, "participant"),
                (&peer, "participant"),
            ];
            let auth_users_sql = accounts
                .iter()
                .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let user_roles_sql = accounts
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "
      insert into auth.users(id,email,email_confirmed_at) values {auth_users_sql};
      insert into public.user_roles(user_id,role) values {user_roles_sql};
      insert into public.organisations(id,name) values({},'Fictional Academy');
      insert into public.course_templates(id,title) values({},'Fictional private workshop');
      insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values({},{},now()+interval '1 day',now()+interval '25 hours');
      update private.delivery_preferences set email_enabled=true where user_id in ({},{});
    ",
                q(&org),
                q(&template),
                q(&course),
                q(&template),
                q(&org),
                q(&session),
                q(&course),
                q(&learner),
                q(&peer),
            ))
            .await?;

            for student in [&learner, &peer] {
                let link = random_uuid();
                db.sql(&format!(
                    "insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
          select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day' from public.profiles where id={};
        insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
          values({},{},'active',{},{},now());",
                    q(&link),
                    q(&org),
                    q(&manager),
                    q(&random_uuid()),
                    q(student),
                    q(&org),
                    q(student),
                    q(&link),
                    q(&manager),
                ))
                .await?;
            }

            request_rpc(
                &db,
                &manager,
                "academy_assign_course_instructor",
                &format!("{},{},{}", q(&course), q(&teacher), q(&random_uuid())),
                "POST",
            )
            .await?;
            request_rpc(
                &db,
                &manager,
                "manage_course_enrolment",
                &format!("{},{},'enrolled'", q(&course), q(&learner)),
                "POST",
            )
            .await?;
            let room =
                request_rpc(&db, &manager, "academy_ensure_course_chat", &q(&course), "POST")
                    .await?;
            let message = request_rpc(
                &db,
                &teacher,
                "send_course_chat_message",
                &format!(
                    "{},'Fictional private message content',{}",
                    q(&room),
                    q(&random_uuid())
                ),
                "POST",
            )
            .await?;

            let file = random_uuid();
            let version = random_uuid();
            let bytes = b"Fictional exact course handout";
            let digest = sha256_hex(bytes);
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values({},{},{},'personal','material','fictional-handout.txt','text/plain',{},'clean',{});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
      values({},{},{},{},1,{},'fictional-handout.txt','text/plain',{},'clean',{},'Fictional scanner receipt');
      update public.documents set current_version_id={} where id={};",
                q(&file),
                q(&teacher),
                q(&teacher),
                bytes.len(),
                q(&random_uuid()),
                q(&version),
                q(&file),
                q(&teacher),
                q(&random_uuid()),
                q(&format!("fictional/{version}")),
                bytes.len(),
                q(&digest),
                q(&version),
                q(&file),
            ))
            .await?;

            let published: Value = serde_json::from_str(
                &request_rpc(
                    &db,
                    &teacher,
                    "academy_course_material_action",
                    &format!(
                        "{},'resource_share',{},'participants','material'",
                        q(&course),
                        q(&version)
                    ),
                    "POST",
                )
                .await?,
            )?;
            let published_id = published["id"]
                .as_str()
                .ok_or_else(|| QaError::new("published resource missing id"))?
                .to_owned();

            db.sql(&format!(
                "update public.course_sessions set starts_at=now()-interval '2 hours',ends_at=now()-interval '1 hour' where id={};",
                q(&session),
            ))
            .await?;
            request_rpc(
                &db,
                &teacher,
                "save_course_session_attendance",
                &format!(
                    "{},{},{},'present',null,null,'Fictional private register note','',0",
                    q(&course),
                    q(&session),
                    q(&learner),
                ),
                "POST",
            )
            .await?;
            let hidden = random_uuid();
            db.sql(&format!(
                "insert into public.notifications(id,user_id,kind,resource_id) values({},{},'claim_confirmed',{});",
                q(&hidden),
                q(&learner),
                q(&random_uuid()),
            ))
            .await?;

            let inbox = load_inbox(&db, &learner, "").await?;
            ContractValidator::academy().validate_rpc_response(
                "notification_inbox",
                200,
                &inbox,
            )?;
            if inbox["quiet_active"] == true {
                let attn = inbox["attention_count"].as_u64().expect("attention_count");
                let unread = inbox["unread_count"].as_u64().expect("unread_count");
                assert!(attn <= unread, "attention_count must be <= unread_count");
            }
            assert_eq!(inbox["unread_count"], 4);
            let items = inbox["items"].as_array().expect("inbox items array");
            let mut kinds: Vec<&str> = items
                .iter()
                .map(|i| i["kind"].as_str().expect("kind"))
                .collect();
            kinds.sort_unstable();
            assert_eq!(
                kinds,
                vec![
                    "academy_course_enrolled",
                    "chat_message",
                    "course_attendance_updated",
                    "course_resource_shared",
                ]
            );
            assert_eq!(
                items
                    .iter()
                    .find(|i| i["kind"] == "academy_course_enrolled")
                    .expect("enrolled item")["href"],
                format!("/courses/{course}/workspace")
            );
            assert_eq!(
                items
                    .iter()
                    .find(|i| i["kind"] == "chat_message")
                    .expect("chat item")["href"],
                format!("/courses/{course}/workspace#course-chat")
            );
            assert_eq!(
                items
                    .iter()
                    .find(|i| i["kind"] == "course_resource_shared")
                    .expect("resource item")["href"],
                format!("/courses/{course}/workspace#course-materials")
            );

            let inbox_json = inbox.to_string();
            for secret in [
                "Fictional private message content",
                "fictional-handout.txt",
                "Fictional private register note",
                hidden.as_str(),
            ] {
                assert!(!inbox_json.contains(secret));
            }
            assert_eq!(
                load_inbox(&db, &peer, "").await?["items"]
                    .as_array()
                    .expect("peer items")
                    .len(),
                0
            );
            assert_eq!(
                db.sql("select count(*) from private.notification_email_outbox")
                    .await?,
                "0"
            );
            assert_eq!(
                db.sql("select count(*) from private.notification_push_outbox")
                    .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select private.notification_delivery_allowed({},'chat_message',{})",
                    q(&learner),
                    q(&message),
                ))
                .await?,
                "f"
            );

            let page = load_inbox(&db, &learner, "false,null,null,1").await?;
            let page_items = page["items"].as_array().expect("page items");
            assert_eq!(page_items.len(), 1);
            let cursor = &page_items[0];
            let cursor_created_at = cursor["created_at"].as_str().expect("cursor created_at");
            let cursor_id = cursor["id"].as_str().expect("cursor id");
            assert_eq!(
                load_inbox(
                    &db,
                    &learner,
                    &format!("false,{},{},1", q(cursor_created_at), q(cursor_id)),
                )
                .await?["items"]
                    .as_array()
                    .expect("next page items")
                    .len(),
                1
            );
            assert_err_matches(mark_notifications(&db, &peer, &[cursor_id], true).await, "42501");
            assert_err_matches(
                mark_notifications(&db, &learner, &[cursor_id, &hidden], true).await,
                "42501",
            );
            assert_eq!(load_inbox(&db, &learner, "").await?["unread_count"], 4);
            assert_eq!(
                mark_notifications(&db, &learner, &[cursor_id], true).await?,
                "1"
            );
            assert_eq!(load_inbox(&db, &learner, "true").await?["unread_count"], 3);
            assert_err_matches(
                request_rpc(&db, &learner, "mark_notifications", "", "GET").await,
                "42501",
            );
            assert_err_matches(
                db.actor(
                    &learner,
                    "set local request.path='/notifications'; set local request.method='GET'; select public.require_portal_access()",
                )
                .await,
                "42501",
            );

            // Same-room synthetic history exercises both sides of the window bound.
            // Equal timestamps keep the UUID tie-breaker observable at the window boundary.
            let history_ids: Vec<String> = (0..805).map(|_| random_uuid()).collect();
            let history_array = format!(
                "array[{}]::uuid[]",
                history_ids
                    .iter()
                    .map(|id| q(id))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            db.sql(&format!(
                "insert into public.messages(id,room_id,sender_id,client_id,request_hash,body)
      select id,{},{},gen_random_uuid(),repeat('0',64),'Fictional older message'
      from unnest({history_array}) ids(id);
      insert into public.notifications(user_id,kind,resource_id,created_at)
      select {},'chat_message',id,'2026-01-01T10:00:00Z'::timestamptz
      from unnest({history_array}) ids(id);",
                q(&room),
                q(&teacher),
                q(&learner),
            ))
            .await?;

            let window = load_inbox(&db, &learner, "p_window_pages => 20").await?;
            let legacy = load_inbox(&db, &learner, "p_limit => 100").await?;
            let window_items = window["items"].as_array().expect("window items");
            let legacy_items = legacy["items"].as_array().expect("legacy items");
            assert_eq!(window_items.len(), 800);
            assert_eq!(&window_items[..100], legacy_items.as_slice());
            assert_eq!(window["unread_count"], legacy["unread_count"]);
            assert_eq!(window["quiet_active"], legacy["quiet_active"]);

            let boundary = window_items.last().expect("boundary item");
            let boundary_created_at = boundary["created_at"]
                .as_str()
                .expect("boundary created_at");
            let boundary_id = boundary["id"].as_str().expect("boundary id");
            let after = load_inbox(
                &db,
                &learner,
                &format!(
                    "p_window_pages => 2,\n      p_before_at => {}, p_before_id => {}",
                    q(boundary_created_at),
                    q(boundary_id)
                ),
            )
            .await?;
            let after_items = after["items"].as_array().expect("after items");
            assert_eq!(after_items.len(), 9);
            let combined_ids: HashSet<&str> = window_items
                .iter()
                .chain(after_items.iter())
                .map(|i| i["id"].as_str().expect("item id"))
                .collect();
            assert_eq!(combined_ids.len(), 809);

            let unread = load_inbox(&db, &learner, "p_window_pages => 2, p_unread_only => true")
                .await?;
            assert_eq!(unread["unread_count"], window["unread_count"]);
            assert!(
                unread["items"]
                    .as_array()
                    .expect("unread items")
                    .iter()
                    .all(|i| i["read_at"].is_null())
            );
            assert_eq!(
                load_inbox(&db, &peer, "p_window_pages => 20").await?["items"]
                    .as_array()
                    .expect("peer window items")
                    .len(),
                0
            );
            assert_err_matches(
                load_inbox(&db, &learner, "p_window_pages => 21").await,
                "22023",
            );
            assert_err_matches(
                load_inbox(
                    &db,
                    &learner,
                    &format!("p_window_pages => 2, p_before_id => {}", q(boundary_id)),
                )
                .await,
                "22023",
            );
            assert_err_matches(
                request_rpc(&db, &learner, "notification_inbox", "p_window_pages => 2", "GET")
                    .await,
                "PT405",
            );

            db.sql(&format!(
                "update public.messages set deleted_at=clock_timestamp(),body=''
      where id=(select resource_id from public.notifications where id={});",
                q(boundary_id)
            ))
            .await?;
            let revalidated = load_inbox(&db, &learner, "p_window_pages => 20").await?;
            assert!(
                revalidated["items"]
                    .as_array()
                    .expect("revalidated items")
                    .iter()
                    .all(|i| i["id"].as_str() != Some(boundary_id))
            );
            assert_eq!(
                revalidated["unread_count"].as_i64().expect("unread_count"),
                window["unread_count"].as_i64().expect("window unread_count") - 1
            );
            db.sql(&format!(
                "delete from public.notifications where user_id={} and resource_id=any({history_array});
      delete from public.messages where id=any({history_array});",
                q(&learner),
            ))
            .await?;

            let acknowledgement = format!(
                "{},'resource_acknowledge',{}",
                q(&course),
                q(&json!({ "id": published_id }).to_string())
            );
            assert_err_matches(
                request_rpc(
                    &db,
                    &peer,
                    "academy_learning_action",
                    &acknowledgement,
                    "POST",
                )
                .await,
                "42501",
            );
            let ack_res: Value = serde_json::from_str(
                &request_rpc(
                    &db,
                    &learner,
                    "academy_learning_action",
                    &acknowledgement,
                    "POST",
                )
                .await?,
            )?;
            assert_eq!(ack_res["id"], json!(published_id));
            request_rpc(
                &db,
                &learner,
                "academy_learning_action",
                &acknowledgement,
                "POST",
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_resource_acknowledgements where resource_id={}",
                    q(&published_id)
                ))
                .await?,
                "1"
            );
            request_rpc(
                &db,
                &teacher,
                "academy_course_material_action",
                &format!("{},'resource_remove',{}", q(&course), q(&published_id)),
                "POST",
            )
            .await?;
            assert_err_matches(
                request_rpc(
                    &db,
                    &learner,
                    "academy_learning_action",
                    &acknowledgement,
                    "POST",
                )
                .await,
                "42501",
            );
            assert!(
                !load_inbox(&db, &learner, "").await?["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .any(|i| i["kind"] == "course_resource_shared")
            );

            configure(false).await?;
            assert_err_matches(load_inbox(&db, &learner, "").await, "42501");
            assert_err_matches(
                load_inbox(&db, &learner, "p_window_pages => 2").await,
                "42501",
            );
            configure(true).await?;

            let mut expired_terms = terms.clone();
            expired_terms.issued_at = time(-5)?;
            expired_terms.starts_at = time(-4)?;
            expired_terms.expires_at = time(-1)?;
            db.sql(&format!(
                "select private.apply_verified_installation_licence({})",
                q(&serde_json::to_string(&expired_terms)?)
            ))
            .await?;
            assert_eq!(
                load_inbox(&db, &learner, "").await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                3
            );
            assert_err_matches(
                mark_notifications(&db, &learner, &[cursor_id], true).await,
                "42501",
            );

            let mut renewed_terms = terms.clone();
            renewed_terms.issued_at = time(-3)?;
            renewed_terms.starts_at = time(-2)?;
            db.sql(&format!(
                "select private.apply_verified_installation_licence({})",
                q(&serde_json::to_string(&renewed_terms)?)
            ))
            .await?;

            request_rpc(
                &db,
                &manager,
                "manage_course_enrolment",
                &format!("{},{},'removed'", q(&course), q(&learner)),
                "POST",
            )
            .await?;
            assert_eq!(
                load_inbox(&db, &learner, "").await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0
            );
            assert_eq!(
                load_inbox(&db, &learner, "p_window_pages => 2").await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where user_id={}",
                    q(&learner)
                ))
                .await?,
                "5"
            );
            println!(
                "PASS {edition}: committed course inbox, 800-row window and older cursor, paging/mark, current scope and no external queues"
            );

            let send_chat = |text: &str| {
                let db = db.clone();
                let teacher = teacher.clone();
                let room = room.clone();
                let text = text.to_owned();
                async move {
                    request_rpc(
                        &db,
                        &teacher,
                        "send_course_chat_message",
                        &format!("{},{},{}", q(&room), q(&text), q(&random_uuid())),
                        "POST",
                    )
                    .await
                }
            };
            let lease_email = || {
                let db = db.clone();
                async move {
                    let rows = deliver_rpc(&db, "lease_notification_emails", "1", "POST").await?;
                    Ok::<Value, QaError>(rows[0].clone())
                }
            };
            let prepare_email = |item: &Value| {
                let db = db.clone();
                let item = item.clone();
                async move {
                    deliver_rpc(&db, "prepare_notification_email", &lease_args(&item)?, "POST")
                        .await
                }
            };
            let authorize_email = |item: &Value, recipient: &str, version: i64| {
                let db = db.clone();
                let item = item.clone();
                let recipient = recipient.to_owned();
                async move {
                    deliver_rpc(
                        &db,
                        "authorize_academy_notification_email",
                        &format!("{},{},{version}", lease_args(&item)?, q(&recipient)),
                        "POST",
                    )
                    .await
                }
            };
            let finish_email = |item: &Value, outcome: &str| {
                let db = db.clone();
                let item = item.clone();
                let outcome = outcome.to_owned();
                async move {
                    deliver_rpc(
                        &db,
                        "finish_notification_email",
                        &format!("{},{}", lease_args(&item)?, q(&outcome)),
                        "POST",
                    )
                    .await
                }
            };

            request_rpc(
                &db,
                &manager,
                "manage_course_enrolment",
                &format!("{},{},'enrolled'", q(&course), q(&learner)),
                "POST",
            )
            .await?;
            let mail_cfg = json!({
                "enabled": true,
                "host": "smtp.example.com",
                "port": 465,
                "security": "implicit_tls",
                "username": "sender@example.invalid",
                "sender_email": "sender@example.invalid",
                "sender_name": "Fictional Academy",
                "password": "fictional-password-only",
            });
            request_rpc(
                &db,
                &manager,
                "save_mail_configuration",
                &format!("0,{},'{{\"enabled\":false}}'", q(&mail_cfg.to_string())),
                "POST",
            )
            .await?;
            assert_eq!(
                db.sql("select count(*) from private.notification_email_outbox")
                    .await?,
                "0"
            );

            save_email(&db, &learner, false, None, None).await?;
            send_chat("Fictional opted-out marker").await?;
            assert_eq!(
                db.sql("select count(*) from private.notification_email_outbox")
                    .await?,
                "0"
            );

            save_email(&db, &learner, true, None, None).await?;
            send_chat("Fictional private opt-in marker").await?;
            assert_eq!(
                db.sql("select count(*) from private.notification_email_outbox")
                    .await?,
                "1"
            );
            assert_err_matches(
                request_rpc(&db, &learner, "lease_notification_emails", "1", "POST").await,
                "42501",
            );
            assert_err_matches(
                deliver_rpc(&db, "lease_notification_emails", "1", "GET").await,
                "42501",
            );
            assert_err_matches(
                deliver_rpc(&db, "refresh_notification_reminders", "1", "POST").await,
                "42501",
            );

            let learner_email = format!("{learner}@example.invalid");
            let scoped = lease_email().await?;
            let prepared = prepare_email(&scoped).await?;
            assert_eq!(prepared["recipient"], json!(learner_email));
            assert_eq!(prepared["kind"], "chat_message");
            assert!(!prepared.to_string().contains("Fictional private opt-in marker"));
            assert_eq!(
                authorize_email(&scoped, "out-of-scope@example.invalid", 1).await?,
                false
            );
            assert_eq!(authorize_email(&scoped, &learner_email, 0).await?, false);
            assert_eq!(finish_email(&scoped, "accepted").await?, false);
            assert_eq!(authorize_email(&scoped, &learner_email, 1).await?, true);
            assert_eq!(authorize_email(&scoped, &learner_email, 1).await?, false);
            assert_eq!(finish_email(&scoped, "accepted").await?, true);
            assert_eq!(finish_email(&scoped, "accepted").await?, true);

            send_chat("Fictional private preference revocation").await?;
            let revoked = lease_email().await?;
            let prepared_revoked = prepare_email(&revoked).await?;
            assert!(
                !prepared_revoked.is_null() && prepared_revoked != json!(false),
                "expected truthy prepared receipt"
            );
            save_email(&db, &learner, false, None, None).await?;
            assert_eq!(authorize_email(&revoked, &learner_email, 1).await?, false);
            finish_email(&revoked, "failed").await?;
            save_email(&db, &learner, true, None, None).await?;

            let quiet_bounds = db
                .sql_json(
                    "select jsonb_build_array(
      to_char(now() at time zone 'UTC', 'HH24:MI'),
      to_char((now()+interval '4 minutes') at time zone 'UTC','HH24:MI')
    )",
                )
                .await?;
            let start = quiet_bounds[0].as_str().expect("quiet start");
            let end = quiet_bounds[1].as_str().expect("quiet end");
            save_email(&db, &learner, true, Some(start), Some(end)).await?;
            send_chat("Fictional private quiet-hours marker").await?;
            let sleeping = lease_email().await?;
            assert!(prepare_email(&sleeping).await?.is_null());
            let sleeping_id = sleeping["id"].as_str().expect("sleeping id");
            assert_eq!(
                db.sql(&format!(
                    "select (state='pending' and attempts=0 and available_at>now()) from private.notification_email_outbox where id={}",
                    q(sleeping_id)
                ))
                .await?,
                "t"
            );
            save_email(&db, &learner, true, None, None).await?;

            send_chat("Fictional private enrolment revocation").await?;
            let withdrawn = lease_email().await?;
            request_rpc(
                &db,
                &manager,
                "manage_course_enrolment",
                &format!("{},{},'removed'", q(&course), q(&learner)),
                "POST",
            )
            .await?;
            assert!(prepare_email(&withdrawn).await?.is_null());
            let withdrawn_id = withdrawn["id"].as_str().expect("withdrawn id");
            assert_eq!(
                db.sql(&format!(
                    "select state from private.notification_email_outbox where id={}",
                    q(withdrawn_id)
                ))
                .await?,
                "suppressed"
            );

            request_rpc(
                &db,
                &manager,
                "manage_course_enrolment",
                &format!("{},{},'enrolled'", q(&course), q(&learner)),
                "POST",
            )
            .await?;
            send_chat("Fictional private licensed access revocation").await?;
            let closed = lease_email().await?;
            let prepared_closed = prepare_email(&closed).await?;
            assert!(
                !prepared_closed.is_null() && prepared_closed != json!(false),
                "expected truthy prepared receipt"
            );
            configure(false).await?;
            assert_err_matches(
                deliver_rpc(&db, "lease_notification_emails", "1", "POST").await,
                "42501",
            );
            assert_err_matches(authorize_email(&closed, &learner_email, 1).await, "42501");
            assert_eq!(finish_email(&closed, "failed").await?, true);

            configure(true).await?;
            send_chat("Fictional queued notice before changing release").await?;
            let superseded = lease_email().await?;
            let mut next_terms = terms.clone();
            next_terms.release_commit = "ba".repeat(20);
            next_terms.issued_at = time(-1)?;
            next_terms.starts_at = time(-1)?;
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: sign_academy_licence(&next_terms, &key.signing_key)?,
                    public_key: key.verifying_key,
                    expected: AcademyExpected::from(&next_terms),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            db.sql(&format!(
                "select private.configure_academy_course_access({},{},true)",
                q(&installation),
                q(&next_terms.release_commit),
            ))
            .await?;
            assert!(prepare_email(&superseded).await?.is_null());
            let superseded_id = superseded["id"].as_str().expect("superseded id");
            assert_eq!(
                db.sql(&format!(
                    "select state from private.notification_email_outbox where id={}",
                    q(superseded_id)
                ))
                .await?,
                "suppressed"
            );
            assert_eq!(
                db.sql("select count(*) from private.notification_push_outbox")
                    .await?,
                "0"
            );
            println!(
                "PASS {edition}: opt-in SMTP, no inbox replay, quiet hours, exact single-use outbox lease, course and licence revocation"
            );
            Ok(())
        })
        .await
        .expect("db_academy_notifications failed");
    }
}
