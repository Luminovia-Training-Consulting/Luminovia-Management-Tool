//! Ported from `scripts/chat-transfer-db-tests.mjs`.
//! Exercise chat export and posting reviewed drafts in an isolated PostgreSQL installation.

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::random_uuid;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

fn parse_ts(raw: &str) -> Result<OffsetDateTime, QaError> {
    OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .map_err(|err| QaError::new(format!("Invalid timestamp '{raw}': {err}")))
}

async fn read_history(
    db: &TestDatabase,
    who: &str,
    room: &str,
    before: Option<(&str, &str)>,
) -> Result<Value, QaError> {
    let args = match before {
        Some((before_at, before_id)) => {
            format!("{},{},{}", q(room), q(before_at), q(before_id))
        }
        None => q(room),
    };
    db.actor_json(who, &format!("select public.export_chat_history({args})"))
        .await
}

async fn room_size(db: &TestDatabase, room: &str) -> Result<i64, QaError> {
    let raw = db
        .sql(&format!(
            "select count(*) from public.messages where room_id={}",
            q(room)
        ))
        .await?;
    raw.parse::<i64>()
        .map_err(|err| QaError::new(format!("Invalid count '{raw}': {err}")))
}

fn doc(bodies: &[&str]) -> Value {
    json!({
        "format": "luminovia.chat.message-drafts",
        "version": 1,
        "messages": bodies.iter().map(|body| json!({ "body": body })).collect::<Vec<_>>(),
    })
}

async fn transfer(
    db: &TestDatabase,
    who: &str,
    payload: &Value,
    apply: bool,
    room: &str,
    request: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "select public.import_chat_message_drafts({},{},{},{apply})",
            q(room),
            q(&payload.to_string()),
            q(request),
        ),
    )
    .await
}

fn receipt(applied: bool, count: i64) -> Value {
    json!({
        "format": "luminovia.chat.message-drafts.receipt",
        "version": 1,
        "applied": applied,
        "count": count,
    })
}

#[tokio::test]
async fn db_chat_transfer() {
    if !crate::qa::require_portal_test_mode("db_chat_transfer") {
        return;
    }

    with_test_database(
        "chat_transfer",
        TestDatabaseOptions::default().verbose(true),
        |db| async move {
            let admin = random_uuid();
            let manager = random_uuid();
            let lecturer = random_uuid();
            let outsider = random_uuid();
            let company_reader = random_uuid();
            let organisation = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let course = random_uuid();

            let accounts = [
                (&admin, "admin", "Fictional Admin"),
                (&manager, "management", "Fictional Manager"),
                (&lecturer, "lecturer", "Fictional Lecturer"),
                (&outsider, "admin", "Other Fictional Admin"),
                (&company_reader, "client", "Fictional Company Contact"),
            ];

            let users_sql = accounts
                .iter()
                .map(|(id, _, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let roles_sql = accounts
                .iter()
                .map(|(id, role, _)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");
            let profiles_sql = accounts
                .iter()
                .map(|(id, _, name)| {
                    format!("update public.profiles set display_name={} where id={};", q(name), q(id))
                })
                .collect::<Vec<_>>()
                .join("\n");

            db.sql(&format!(
                "
    insert into auth.users(id,email,email_confirmed_at) values
      {users_sql};
    insert into public.user_roles(user_id,role) values
      {roles_sql};
    {profiles_sql}
    insert into public.organisations(id,name) values ({},'Fictional company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values ({},{});
    insert into public.course_templates(id,title) values ({},'Fictional course');
    insert into public.course_runs(id,template_id,organisation_id)
      values ({},{},{});
    insert into private.company_premium_settings(organisation_id,enabled,activation)
      values ({},true,true) on conflict(organisation_id) do update set enabled=true,activation=true;
    insert into public.chat_rooms(id,kind,course_run_id,title)
      values ({},'participant_course',{},'Fictional course chat');
    insert into public.chat_members(room_id,user_id) values ({},{});
  ",
                q(&organisation),
                q(&company_reader),
                q(&organisation),
                q(&template),
                q(&run),
                q(&template),
                q(&organisation),
                q(&organisation),
                q(&course),
                q(&run),
                q(&course),
                q(&admin),
            ))
            .await?;

            let topic = db
                .actor(
                    &manager,
                    &format!(
                        "select public.create_chat_group('Fictional group',array[{},{}]::uuid[])",
                        q(&lecturer),
                        q(&admin),
                    ),
                )
                .await?;
            let direct = db
                .actor(&lecturer, &format!("select public.create_dm({})", q(&admin)))
                .await?;

            let empty = read_history(&db, &manager, &topic, None).await?;
            assert_eq!(
                empty["room"],
                json!({ "kind": "topic", "title": "Fictional group" })
            );
            assert_eq!(empty["format"], "luminovia.chat.history");
            assert_eq!(empty["version"], 1);
            assert!(parse_ts(empty["exported_at"].as_str().unwrap()).is_ok());
            assert_eq!(empty["messages"], json!([]));
            assert_eq!(
                read_history(&db, &lecturer, &direct, None).await?["room"]["title"],
                "Fictional Admin"
            );

            let err = read_history(&db, &outsider, &direct, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            let err = read_history(&db, &outsider, &topic, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            let err = read_history(&db, &company_reader, &course, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            assert_eq!(
                read_history(&db, &admin, &course, None).await?["messages"],
                json!([])
            );

            db.actor(
                &admin,
                &format!("select public.set_course_chat_protection({},false,true,0)", q(&run)),
            )
            .await?;
            let err = read_history(&db, &admin, &course, None)
                .await
                .expect_err("expected PT403");
            assert!(err.matches("PT403"), "unexpected error: {err}");
            let err = transfer(
                &db,
                &admin,
                &doc(&["Protected import"]),
                true,
                &course,
                &random_uuid(),
            )
            .await
            .expect_err("expected PT403");
            assert!(err.matches("PT403"), "unexpected error: {err}");

            db.actor(
                &admin,
                &format!("select public.set_course_chat_protection({},false,false,1)", q(&run)),
            )
            .await?;
            db.sql(&format!(
                "insert into public.chat_members(room_id,user_id) values ({},{})",
                q(&course),
                q(&company_reader),
            ))
            .await?;
            assert_eq!(
                transfer(
                    &db,
                    &company_reader,
                    &doc(&["Own course draft"]),
                    true,
                    &course,
                    &random_uuid(),
                )
                .await?,
                receipt(true, 1)
            );
            assert_eq!(
                read_history(&db, &company_reader, &course, None).await?["messages"][0]
                    ["sender_name"],
                "Fictional Company Contact"
            );

            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={}",
                q(&company_reader),
            ))
            .await?;
            let err = read_history(&db, &company_reader, &course, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            let err = transfer(
                &db,
                &company_reader,
                &doc(&["Old entitlement"]),
                true,
                &course,
                &random_uuid(),
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");

            let hidden = random_uuid();
            let deleted = random_uuid();
            let old = random_uuid();
            let current = random_uuid();
            db.actor(&admin, "select public.set_chat_retention_policy(null,8,0)")
                .await?;
            db.sql(&format!(
                "
    insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,created_at,edited_at,deleted_at) values
      ({},{},{},gen_random_uuid(),'fixture','Visible to others',now()-interval '2 hours',null,null),
      ({},{},{},gen_random_uuid(),'fixture','Retained revision content',now()-interval '2 hours',null,now()),
      ({},{},{},gen_random_uuid(),'fixture','Expired before cleanup',now()-interval '10 hours',null,null),
      ({},{},{},gen_random_uuid(),'fixture','Visible text',now()-interval '1 hour',now(),null);
  ",
                q(&hidden),
                q(&topic),
                q(&lecturer),
                q(&deleted),
                q(&topic),
                q(&lecturer),
                q(&old),
                q(&topic),
                q(&lecturer),
                q(&current),
                q(&topic),
                q(&lecturer),
            ))
            .await?;

            db.actor(&manager, &format!("select public.hide_chat_message({})", q(&hidden)))
                .await?;
            let scoped = read_history(&db, &manager, &topic, None).await?;
            let scoped_msgs = scoped["messages"].as_array().unwrap();
            let scoped_bodies: Vec<&str> = scoped_msgs
                .iter()
                .map(|m| m["body"].as_str().unwrap())
                .collect();
            assert_eq!(scoped_bodies, vec!["Visible text"]);
            let mut msg_keys: Vec<&str> = scoped_msgs[0]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            msg_keys.sort();
            assert_eq!(
                msg_keys,
                vec!["body", "created_at", "edited_at", "sender_name"]
            );
            assert_eq!(scoped_msgs[0]["sender_name"], "Fictional Lecturer");
            assert!(
                parse_ts(scoped_msgs[0]["edited_at"].as_str().unwrap())?
                    > parse_ts(scoped_msgs[0]["created_at"].as_str().unwrap())?
            );

            let admin_scoped = read_history(&db, &admin, &topic, None).await?;
            let admin_bodies: Vec<&str> = admin_scoped["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["body"].as_str().unwrap())
                .collect();
            assert_eq!(admin_bodies, vec!["Visible to others", "Visible text"]);
            assert_eq!(
                room_size(&db, &topic).await?,
                4,
                "expiry should take effect in downloads before physical pruning"
            );

            db.actor(
                &manager,
                &format!("select public.set_chat_retention_policy({},0,0)", q(&topic)),
            )
            .await?;
            assert_eq!(
                read_history(&db, &manager, &topic, None).await?["messages"][0]["body"],
                "Expired before cleanup"
            );
            db.actor(
                &manager,
                &format!("select public.clear_personal_chat({})", q(&topic)),
            )
            .await?;
            assert_eq!(
                read_history(&db, &manager, &topic, None).await?["messages"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            assert_eq!(
                read_history(&db, &admin, &topic, None).await?["messages"]
                    .as_array()
                    .unwrap()
                    .len(),
                3
            );
            println!(
                "PASS chat export uses membership, effective retention, individual visibility and course transfer protection"
            );

            let optimistic = doc(&["The first draft", "Second draft\nTwo lines"]);
            let request = random_uuid();
            assert_eq!(
                transfer(&db, &manager, &optimistic, false, &topic, &request).await?,
                receipt(false, 2)
            );
            assert_eq!(room_size(&db, &topic).await?, 4);

            let invalid_payloads = [
                empty.clone(),
                doc(&[]),
                doc(&["\n\t "]),
                doc(&["Text"; 6]),
                json!({
                    "format": "luminovia.chat.message-drafts",
                    "version": 1,
                    "messages": [{ "body": "Message" }],
                    "recipient": lecturer,
                }),
                json!({
                    "format": "luminovia.chat.message-drafts",
                    "version": 1,
                    "messages": [{ "body": "Text", "sender_id": lecturer }],
                }),
                json!({
                    "format": "luminovia.chat.message-drafts",
                    "version": 1,
                    "messages": [{ "body": "Text", "created_at": "2021-01-01" }],
                }),
            ];
            for invalid in &invalid_payloads {
                let err = transfer(&db, &manager, invalid, true, &topic, &random_uuid())
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "unexpected error: {err}");
            }

            let err = transfer(&db, &lecturer, &optimistic, true, &topic, &random_uuid())
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            let err = transfer(&db, &outsider, &optimistic, true, &topic, &random_uuid())
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            assert_eq!(room_size(&db, &topic).await?, 4);

            let (c1, c2) = tokio::join!(
                transfer(&db, &manager, &optimistic, true, &topic, &request),
                transfer(&db, &manager, &optimistic, true, &topic, &request),
            );
            assert_eq!([c1?, c2?], [receipt(true, 2), receipt(true, 2)]);
            assert_eq!(room_size(&db, &topic).await?, 6);
            assert_eq!(
                db.sql(&format!(
                    "select private.deletion_selector(private.deletion_scope('chat_room',{}),'private.chat_message_draft_imports') is not null",
                    q(&topic),
                ))
                .await?,
                "t"
            );

            let manager_read = read_history(&db, &manager, &topic, None).await?;
            let manager_pairs: Vec<(&str, &str)> = manager_read["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| (m["body"].as_str().unwrap(), m["sender_name"].as_str().unwrap()))
                .collect();
            assert_eq!(
                manager_pairs,
                vec![
                    ("The first draft", "Fictional Manager"),
                    ("Second draft\nTwo lines", "Fictional Manager"),
                ]
            );

            let err = transfer(
                &db,
                &manager,
                &doc(&["Edited retry"]),
                true,
                &topic,
                &request,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "unexpected error: {err}");

            let err = transfer(
                &db,
                &manager,
                &doc(&["Edited retry"]),
                true,
                &direct,
                &request,
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.messages where sender_id={} and room_id={} and body like 'chat-v1:%'",
                    q(&manager),
                    q(&topic),
                ))
                .await?,
                "2"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications notice join public.messages message on message.id=notice.resource_id where message.room_id={} and message.sender_id={} and notice.kind='chat_message'",
                    q(&topic),
                    q(&manager),
                ))
                .await?,
                "4"
            );

            // Fail the second native send at the ordinary rate limit. The earlier send,
            // its inbox notices and the import receipt must roll back together.
            db.sql(&format!(
                "insert into public.messages(room_id,sender_id,client_id,request_hash,body)
    select {},{},gen_random_uuid(),'fixture','Fictional rate fixture'
    from generate_series(1,27)",
                q(&topic),
                q(&manager),
            ))
            .await?;
            assert_eq!(room_size(&db, &topic).await?, 33);

            let capped_request = random_uuid();
            let err = transfer(
                &db,
                &manager,
                &doc(&["Rate test one", "Rate test two"]),
                true,
                &topic,
                &capped_request,
            )
            .await
            .expect_err("expected P0001");
            assert!(err.matches("P0001"), "unexpected error: {err}");
            assert_eq!(room_size(&db, &topic).await?, 33);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.chat_message_draft_imports where request_id={}",
                    q(&capped_request),
                ))
                .await?,
                "0"
            );

            db.sql(&format!(
                "update public.user_roles set role='lecturer' where user_id={} and role='management'",
                q(&manager),
            ))
            .await?;
            let err = transfer(&db, &manager, &optimistic, true, &topic, &request)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");

            db.sql(&format!(
                "update public.chat_members set removed_at=now() where room_id={} and user_id={}",
                q(&topic),
                q(&manager),
            ))
            .await?;
            let err = read_history(&db, &manager, &topic, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            println!(
                "PASS message draft preview sends nothing, active role and membership gate apply, and native sends retry atomically"
            );

            // Fixture rows take the ordinary encrypted-at-rest path while exercising
            // the cap and stable chronological order in a room older than one page.
            db.sql(&format!(
                "insert into public.messages(room_id,sender_id,client_id,request_hash,body,created_at)
    select {},{},gen_random_uuid(),'fixture','Number ' || position,
      now()-interval '1 day'+make_interval(secs=>position)
    from generate_series(1,501) position",
                q(&topic),
                q(&lecturer),
            ))
            .await?;

            let bounded = read_history(&db, &admin, &topic, None).await?;
            assert_eq!(bounded["has_older_messages"], true);
            let bounded_msgs = bounded["messages"].as_array().unwrap();
            assert_eq!(bounded_msgs.len(), 500);
            for window in bounded_msgs.windows(2) {
                assert!(
                    parse_ts(window[1]["created_at"].as_str().unwrap())?
                        >= parse_ts(window[0]["created_at"].as_str().unwrap())?
                );
            }
            assert!(
                !bounded_msgs
                    .iter()
                    .any(|m| m["body"].as_str() == Some("Number 1"))
            );

            let next_before_at = bounded["next_before_at"].as_str().unwrap();
            let next_before_id = bounded["next_before_id"].as_str().unwrap();
            let older =
                read_history(&db, &admin, &topic, Some((next_before_at, next_before_id))).await?;
            assert_eq!(older["has_older_messages"], false);
            assert!(older["next_before_at"].is_null());
            assert!(older["next_before_id"].is_null());
            let older_msgs = older["messages"].as_array().unwrap();
            assert!(
                older_msgs
                    .iter()
                    .any(|m| m["body"].as_str() == Some("Number 1"))
            );
            assert!(
                parse_ts(older_msgs.last().unwrap()["created_at"].as_str().unwrap())?
                    < parse_ts(bounded_msgs[0]["created_at"].as_str().unwrap())?
            );

            let err = read_history(&db, &outsider, &topic, Some((next_before_at, next_before_id)))
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");

            let err = db
                .actor(
                    &admin,
                    &format!(
                        "select public.export_chat_history({},null,{})",
                        q(&topic),
                        q(next_before_id),
                    ),
                )
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "unexpected error: {err}");

            assert_eq!(
                db.sql(
                    "select has_function_privilege('anon','public.export_chat_history(uuid,timestamptz,uuid)','EXECUTE')
    or has_function_privilege('service_role','public.import_chat_message_drafts(uuid,jsonb,uuid,boolean)','EXECUTE')
    or has_table_privilege('authenticated','private.chat_message_draft_imports','SELECT')"
                )
                .await?,
                "f"
            );
            println!(
                "PASS chat history is capped at 500 visible entries, reports omitted history and grants only actor-scoped use"
            );
            Ok(())
        },
    )
    .await
    .expect("db_chat_transfer failed");
}
