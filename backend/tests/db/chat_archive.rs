//! Replay the real chat archive functions in one isolated PostgreSQL installation.
//! Ported from `scripts/chat-archive-db-tests.mjs`.

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q};

async fn rpc_json(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, qa::QaError> {
    db.actor_json(who, &format!("select public.{expression}"))
        .await
}

async fn export_archive(db: &TestDatabase, who: &str, from: &str) -> Result<Value, qa::QaError> {
    rpc_json(db, who, &format!("export_chat_archive({})", q(from))).await
}

async fn import_archive(
    db: &TestDatabase,
    file: &Value,
    who: &str,
    to: &str,
    request: &str,
    apply: bool,
) -> Result<Value, qa::QaError> {
    let file_json = serde_json::to_string(file)?;
    rpc_json(
        db,
        who,
        &format!(
            "import_chat_archive({},{},{},{apply})",
            q(to),
            q(&file_json),
            q(request),
        ),
    )
    .await
}

async fn list_archives(db: &TestDatabase, who: &str, from: &str) -> Result<Value, qa::QaError> {
    rpc_json(db, who, &format!("list_chat_archives({})", q(from))).await
}

async fn read_archive(
    db: &TestDatabase,
    id: &str,
    who: &str,
    from: &str,
    before: Option<i64>,
) -> Result<Value, qa::QaError> {
    let before_sql = match before {
        Some(pos) => pos.to_string(),
        None => "null".to_owned(),
    };
    rpc_json(
        db,
        who,
        &format!("read_chat_archive({},{},{before_sql})", q(from), q(id)),
    )
    .await
}

async fn remove_archive(
    db: &TestDatabase,
    room: &str,
    id: &str,
    who: &str,
) -> Result<Value, qa::QaError> {
    rpc_json(
        db,
        who,
        &format!("delete_chat_archive({},{})", q(room), q(id)),
    )
    .await
}

async fn live_count(db: &TestDatabase, room: &str) -> Result<i64, qa::QaError> {
    db.sql(&format!(
        "select count(*) from public.messages where room_id={}",
        q(room)
    ))
    .await?
    .parse()
    .map_err(|e| qa::QaError::new(format!("parse live_count: {e}")))
}

async fn notices_count(db: &TestDatabase) -> Result<i64, qa::QaError> {
    db.sql("select count(*) from public.notifications where kind='chat_message'")
        .await?
        .parse()
        .map_err(|e| qa::QaError::new(format!("parse notices_count: {e}")))
}

async fn rest_gate(
    db: &TestDatabase,
    learner: &str,
    path: &str,
    method: &str,
    profile: &str,
) -> Result<String, qa::QaError> {
    let headers = serde_json::to_string(&json!({ "accept-profile": profile }))?;
    db.actor(
        learner,
        &format!(
            "set local request.path={};
        set local request.method={};
        set local request.headers={};
        select public.require_portal_access();",
            q(&format!("/rpc/{path}")),
            q(method),
            q(&headers),
        ),
    )
    .await
}

#[tokio::test]
async fn db_chat_archive() {
    if !qa::require_portal_test_mode("db_chat_archive") {
        return;
    }

    qa::db::with_test_database(
        "chat_archive",
        TestDatabaseOptions::default().verbose(true),
        |db| async move {
            let manager = qa::util::random_uuid();
            let lecturer = qa::util::random_uuid();
            let outsider = qa::util::random_uuid();
            let learner = qa::util::random_uuid();
            let company_reader = qa::util::random_uuid();
            let organisation = qa::util::random_uuid();
            let template = qa::util::random_uuid();
            let run = qa::util::random_uuid();
            let course = qa::util::random_uuid();

            let people = [
                (manager.as_str(), "admin", "Fictional Manager"),
                (lecturer.as_str(), "lecturer", "Fictional Lecturer"),
                (outsider.as_str(), "admin", "Fictional Outsider"),
                (learner.as_str(), "participant", "Fictional Learner"),
                (
                    company_reader.as_str(),
                    "client",
                    "Fictional Company Contact",
                ),
            ];

            let user_values = people
                .iter()
                .map(|(id, _, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let role_values = people
                .iter()
                .map(|(id, role, _)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");
            let profile_updates = people
                .iter()
                .map(|(id, _, name)| {
                    format!(
                        "update public.profiles set display_name={} where id={};",
                        q(name),
                        q(id)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");

            db.sql(&format!(
                "
      insert into auth.users(id,email,email_confirmed_at) values
        {user_values};
      insert into public.user_roles(user_id,role) values
        {role_values};
      {profile_updates}
      insert into public.organisations(id,name) values ({org_q},'Fictional company');
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values ({reader_q},{org_q});
      insert into public.course_templates(id,title) values ({tpl_q},'Fictional course');
      insert into public.course_runs(id,template_id,organisation_id)
        values ({run_q},{tpl_q},{org_q});
      insert into private.company_premium_settings(organisation_id,enabled,activation)
        values ({org_q},true,true) on conflict(organisation_id) do update set enabled=true,activation=true;
      insert into public.chat_rooms(id,kind,course_run_id,title)
        values ({course_q},'participant_course',{run_q},'Fictional course chat');
      insert into public.chat_members(room_id,user_id) values ({course_q},{mgr_q});
    ",
                org_q = q(&organisation),
                reader_q = q(&company_reader),
                tpl_q = q(&template),
                run_q = q(&run),
                course_q = q(&course),
                mgr_q = q(&manager),
            ))
            .await?;

            let room = db
                .actor(
                    &manager,
                    &format!(
                        "select public.create_chat_group('Fictional archive room',array[{}]::uuid[])",
                        q(&lecturer)
                    ),
                )
                .await?;
            let alternate = db
                .actor(&manager, &format!("select public.create_dm({})", q(&lecturer)))
                .await?;

            let empty = export_archive(&db, &manager, &room).await?;
            assert_eq!(
                empty["room"],
                json!({
                    "id": room,
                    "kind": "topic",
                    "title": "Fictional archive room",
                })
            );
            assert_eq!(empty["messages"], json!([]));
            let empty_proof = empty["proof"].as_str().ok_or("missing empty.proof")?;
            assert!(
                qa::contracts::ecma_regex_matches(
                    r"^chat-hmac-v\d+:[0-9a-f]{64}$",
                    empty_proof
                )?,
                "unexpected proof {empty_proof}"
            );

            let empty_request = qa::util::random_uuid();
            let empty_preview =
                import_archive(&db, &empty, &manager, &room, &empty_request, false).await?;
            assert_eq!(empty_preview["applied"], false);
            assert_eq!(empty_preview["archive_id"], Value::Null);
            assert_eq!(empty_preview["message_count"], 0);

            let err = import_archive(
                &db,
                &empty,
                &lecturer,
                &room,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let err = import_archive(
                &db,
                &empty,
                &manager,
                &alternate,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let mut unsigned = empty.clone();
            unsigned
                .as_object_mut()
                .ok_or("empty must be object")?
                .remove("proof");
            let err = import_archive(
                &db,
                &unsigned,
                &manager,
                &room,
                &qa::util::random_uuid(),
                true,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let legacy_empty =
                rpc_json(&db, &manager, &format!("export_chat_history({})", q(&room))).await?;
            let err = import_archive(
                &db,
                &legacy_empty,
                &manager,
                &room,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let empty_saved =
                import_archive(&db, &empty, &manager, &room, &empty_request, true).await?;
            assert_eq!(empty_saved["applied"], true);
            assert_eq!(empty_saved["message_count"], 0);
            let empty_saved_id = empty_saved["archive_id"]
                .as_str()
                .ok_or("missing empty_saved.archive_id")?;
            assert_eq!(
                list_archives(&db, &manager, &room).await?["items"][0]["id"],
                empty_saved_id
            );
            assert_eq!(
                read_archive(&db, empty_saved_id, &manager, &room, None).await?["messages"],
                json!([])
            );
            assert_eq!(
                import_archive(&db, &empty, &manager, &room, &empty_request, true).await?
                    ["duplicate"],
                true
            );
            assert_eq!(live_count(&db, &room).await?, 0);
            assert_eq!(
                remove_archive(&db, &room, empty_saved_id, &manager).await?,
                json!({ "deleted": true })
            );
            println!("PASS authentic empty exports round-trip without creating live messages");

            let err = export_archive(&db, &outsider, &room)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = export_archive(&db, &company_reader, &course)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                export_archive(&db, &manager, &course).await?["messages"],
                json!([])
            );
            db.actor(
                &manager,
                &format!("select public.set_course_chat_protection({},false,true,0)", q(&run)),
            )
            .await?;
            let err = export_archive(&db, &manager, &course)
                .await
                .expect_err("expected PT403");
            assert!(err.matches("PT403"), "{err}");

            let parent = qa::util::random_uuid();
            let child = qa::util::random_uuid();
            let document = qa::util::random_uuid();
            let version = qa::util::random_uuid();
            db.sql(&format!(
                "
      insert into public.documents(id,owner_id,uploaded_by,room_id,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values ({doc_q},{lec_q},{lec_q},{room_q},'room','chat','Fictional.pdf','application/pdf',32,'clean',gen_random_uuid());
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values ({ver_q},{doc_q},{lec_q},gen_random_uuid(),1,'fixture/private-path','Fictional.pdf','application/pdf',32,'clean',repeat('1',64));
      update public.documents set current_version_id={ver_q} where id={doc_q};
      insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,created_at)
        values ({par_q},{room_q},{lec_q},gen_random_uuid(),'fixture','Original private body',now()-interval '2 hours');
      insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,document_id,created_at,edited_at)
        values ({chi_q},{room_q},{lec_q},gen_random_uuid(),'fixture','Archived reply',{doc_q},now()-interval '1 hour',now());
      insert into private.chat_message_replies(message_id,reply_to_id) values ({chi_q},{par_q});
      insert into public.message_reactions(message_id,user_id,emoji) values
        ({chi_q},{lec_q},'👍'),({chi_q},{mgr_q},'👍');
      insert into public.messages(room_id,sender_id,client_id,request_hash,body,created_at)
        select {room_q},{lec_q},gen_random_uuid(),'fixture','Message ' || n,now()-interval '30 minutes'+make_interval(secs=>n)
        from generate_series(1,500) n;
    ",
                doc_q = q(&document),
                lec_q = q(&lecturer),
                room_q = q(&room),
                ver_q = q(&version),
                par_q = q(&parent),
                chi_q = q(&child),
                mgr_q = q(&manager),
            ))
            .await?;

            let file = export_archive(&db, &manager, &room).await?;
            assert_eq!(file["format"], "luminovia.chat.archive");
            assert_eq!(file["version"], 1);
            let file_messages = file["messages"]
                .as_array()
                .ok_or("file.messages must be array")?;
            assert_eq!(file_messages.len(), 502);
            assert_eq!(file_messages[0]["id"], parent);
            assert_eq!(
                file_messages[1]["reactions"],
                json!([{ "emoji": "👍", "count": 2 }])
            );
            assert_eq!(
                file_messages[1]["attachment"],
                json!({
                    "name": "Fictional.pdf",
                    "mime_type": "application/pdf",
                    "size_bytes": 32,
                })
            );
            assert_eq!(file_messages[1]["reply_to_id"], parent);

            let edited_at_str = file_messages[1]["edited_at"]
                .as_str()
                .ok_or("missing edited_at")?;
            let created_at_str = file_messages[1]["created_at"]
                .as_str()
                .ok_or("missing created_at")?;
            let edited_at = OffsetDateTime::parse(edited_at_str, &Rfc3339)
                .map_err(|e| qa::QaError::new(format!("parse edited_at: {e}")))?;
            let created_at = OffsetDateTime::parse(created_at_str, &Rfc3339)
                .map_err(|e| qa::QaError::new(format!("parse created_at: {e}")))?;
            assert!(edited_at > created_at);

            let file_serialized = serde_json::to_string(&file)?;
            assert!(!file_serialized.contains("fixture/private-path"));
            assert!(!file_serialized.contains(&version));

            let baseline_notices = notices_count(&db).await?;
            let request = qa::util::random_uuid();
            let preview = import_archive(&db, &file, &manager, &room, &request, false).await?;
            assert_eq!(preview["applied"], false);
            assert_eq!(preview["archive_id"], Value::Null);
            assert_eq!(preview["message_count"], 502);
            assert_eq!(
                list_archives(&db, &manager, &room).await?,
                json!({ "items": [] })
            );

            let err = import_archive(
                &db,
                &file,
                &lecturer,
                &room,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let err = import_archive(
                &db,
                &file,
                &outsider,
                &room,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = import_archive(
                &db,
                &file,
                &manager,
                &alternate,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let mut changed = file.clone();
            changed["messages"][0]["body"] = json!("Fabricated original");
            let err = import_archive(
                &db,
                &changed,
                &manager,
                &room,
                &qa::util::random_uuid(),
                true,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let mut bad_proof = file.clone();
            bad_proof["proof"] = json!(format!("chat-hmac-v999999:{}", "a".repeat(64)));
            let err = import_archive(
                &db,
                &bad_proof,
                &manager,
                &room,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let (s0, s1) = tokio::join!(
                import_archive(&db, &file, &manager, &room, &request, true),
                import_archive(&db, &file, &manager, &room, &request, true),
            );
            let s0 = s0?;
            let s1 = s1?;
            let archive_id = s0["archive_id"]
                .as_str()
                .ok_or("missing stored[0].archive_id")?
                .to_owned();
            assert_eq!(s1["archive_id"], archive_id);
            let mut dups = vec![
                s0["duplicate"].as_bool().ok_or("missing s0.duplicate")?,
                s1["duplicate"].as_bool().ok_or("missing s1.duplicate")?,
            ];
            dups.sort();
            assert_eq!(dups, vec![false, true]);

            assert_eq!(
                import_archive(&db, &file, &manager, &room, &qa::util::random_uuid(), true)
                    .await?["archive_id"],
                archive_id
            );
            assert_eq!(live_count(&db, &room).await?, 502);
            assert_eq!(notices_count(&db).await?, baseline_notices);
            assert_eq!(
                list_archives(&db, &manager, &room).await?["items"][0]["message_count"],
                502
            );
            assert_eq!(
                list_archives(&db, &lecturer, &room).await?,
                json!({ "items": [] })
            );

            let err = read_archive(&db, &archive_id, &lecturer, &room, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = read_archive(&db, &archive_id, &manager, &alternate, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                remove_archive(&db, &room, &archive_id, &lecturer).await?,
                json!({ "deleted": false })
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.chat_archive_messages
      where archive_id={} and ciphertext like 'chat-v1:%'",
                    q(&archive_id),
                ))
                .await?,
                "502"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where resource_id={}
      and action='chat.archive.imported' and details='{{}}'::jsonb",
                    q(&archive_id),
                ))
                .await?,
                "1"
            );

            let mut all_pages: Vec<Value> = Vec::new();
            let mut before: Option<i64> = None;
            loop {
                let page = read_archive(&db, &archive_id, &manager, &room, before).await?;
                let page_messages = page["messages"]
                    .as_array()
                    .ok_or("page.messages must be array")?;
                assert!(page_messages.len() <= 100);
                let mut combined = page_messages.clone();
                combined.extend(all_pages);
                all_pages = combined;
                before = page["next_before_position"].as_i64();
                if before.is_none() {
                    assert_eq!(page["next_before_position"], Value::Null);
                    break;
                }
            }
            let expected_pages: Vec<Value> = file_messages
                .iter()
                .enumerate()
                .map(|(index, message)| {
                    let mut m = message.clone();
                    if let Some(obj) = m.as_object_mut() {
                        obj.insert("position".to_owned(), json!(index + 1));
                    }
                    m
                })
                .collect();
            assert_eq!(all_pages, expected_pages);

            let err = read_archive(&db, &archive_id, &manager, &room, Some(0))
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            println!("PASS full archive round-trip, authentic same-account sources, encryption, stable browsing and no live sends");

            let legacy =
                rpc_json(&db, &manager, &format!("export_chat_history({})", q(&room))).await?;
            assert_eq!(
                legacy["messages"]
                    .as_array()
                    .ok_or("legacy.messages must be array")?
                    .len(),
                500
            );
            assert_eq!(legacy["has_older_messages"], true);
            let next_before_at = legacy["next_before_at"]
                .as_str()
                .ok_or("missing next_before_at")?;
            let next_before_id = legacy["next_before_id"]
                .as_str()
                .ok_or("missing next_before_id")?;
            let older = rpc_json(
                &db,
                &manager,
                &format!(
                    "export_chat_history({},{},{})",
                    q(&room),
                    q(next_before_at),
                    q(next_before_id),
                ),
            )
            .await?;
            let legacy_archive = import_archive(
                &db,
                &older,
                &manager,
                &room,
                &qa::util::random_uuid(),
                true,
            )
            .await?;
            assert_eq!(legacy_archive["source"], "legacy");
            assert_eq!(legacy_archive["message_count"], 2);

            let mut fabricated_legacy = older.clone();
            fabricated_legacy["messages"][0]["sender_name"] = json!("Different sender");
            let err = import_archive(
                &db,
                &fabricated_legacy,
                &manager,
                &room,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let err = import_archive(
                &db,
                &older,
                &manager,
                &alternate,
                &qa::util::random_uuid(),
                false,
            )
            .await
            .expect_err("expected 22023 or PT409");
            assert!(err.matches("22023") || err.matches("PT409"), "{err}");

            let refreshed_file = export_archive(&db, &manager, &room).await?;
            let err = import_archive(&db, &refreshed_file, &manager, &room, &request, true)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            db.sql(&format!(
                "update public.documents set deleted_at=clock_timestamp() where id={}",
                q(&document)
            ))
            .await?;
            assert_eq!(
                read_archive(&db, &archive_id, &manager, &room, Some(3)).await?["messages"][1]
                    ["attachment"],
                Value::Null
            );
            db.actor(
                &manager,
                &format!("select public.hide_chat_message({})", q(&parent)),
            )
            .await?;
            let without_parent = read_archive(&db, &archive_id, &manager, &room, Some(3)).await?;
            let without_parent_ids: Vec<&str> = without_parent["messages"]
                .as_array()
                .ok_or("without_parent.messages must be array")?
                .iter()
                .filter_map(|m| m["id"].as_str())
                .collect();
            assert_eq!(without_parent_ids, vec![child.as_str()]);
            assert_eq!(without_parent["messages"][0]["reply_to_id"], Value::Null);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.chat_archive_messages
      where archive_id={} and message_id={}",
                    q(&archive_id),
                    q(&parent),
                ))
                .await?,
                "0"
            );

            db.actor(
                &lecturer,
                &format!("select public.delete_message({})", q(&child)),
            )
            .await?;
            assert_eq!(
                read_archive(&db, &archive_id, &manager, &room, Some(3)).await?["messages"]
                    .as_array()
                    .ok_or("messages must be array")?
                    .len(),
                0
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.chat_archive_messages where message_id={}",
                    q(&child)
                ))
                .await?,
                "0"
            );

            db.sql(&format!(
                "update public.chat_members set removed_at=now() where room_id={} and user_id={}",
                q(&room),
                q(&manager),
            ))
            .await?;
            let err = read_archive(&db, &archive_id, &manager, &room, None)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = list_archives(&db, &manager, &room)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "update public.chat_members set removed_at=null where room_id={} and user_id={}",
                q(&room),
                q(&manager),
            ))
            .await?;
            let legacy_archive_id = legacy_archive["archive_id"]
                .as_str()
                .ok_or("missing legacy_archive.archive_id")?;
            assert_eq!(
                remove_archive(&db, &room, legacy_archive_id, &manager).await?,
                json!({ "deleted": true })
            );
            assert_eq!(
                remove_archive(&db, &room, legacy_archive_id, &manager).await?,
                json!({ "deleted": false })
            );
            println!("PASS legacy proven rows, changed inputs, current entitlement, hidden/deleted text, and attachment retraction");

            let expired = qa::util::random_uuid();
            let recent = qa::util::random_uuid();
            db.sql(&format!(
                "
      insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,created_at) values
        ({exp_q},{alt_q},{lec_q},gen_random_uuid(),'fixture','Expired archive body',now()-interval '12 hours'),
        ({rec_q},{alt_q},{lec_q},gen_random_uuid(),'fixture','Still visible',now()-interval '1 hour');
    ",
                exp_q = q(&expired),
                alt_q = q(&alternate),
                lec_q = q(&lecturer),
                rec_q = q(&recent),
            ))
            .await?;

            let dm_file = export_archive(&db, &manager, &alternate).await?;
            let dm_saved = import_archive(
                &db,
                &dm_file,
                &manager,
                &alternate,
                &qa::util::random_uuid(),
                true,
            )
            .await?;
            let dm_saved_id = dm_saved["archive_id"]
                .as_str()
                .ok_or("missing dm_saved.archive_id")?;
            db.actor(&manager, "select public.set_chat_retention_policy(null,8,0)")
                .await?;

            let exported_dm = export_archive(&db, &manager, &alternate).await?;
            let exported_dm_ids: Vec<&str> = exported_dm["messages"]
                .as_array()
                .ok_or("messages array")?
                .iter()
                .filter_map(|m| m["id"].as_str())
                .collect();
            assert_eq!(exported_dm_ids, vec![recent.as_str()]);

            let read_dm = read_archive(&db, dm_saved_id, &manager, &alternate, None).await?;
            let read_dm_ids: Vec<&str> = read_dm["messages"]
                .as_array()
                .ok_or("messages array")?
                .iter()
                .filter_map(|m| m["id"].as_str())
                .collect();
            assert_eq!(read_dm_ids, vec![recent.as_str()]);

            db.sql("select private.prune_chat_messages()").await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.chat_archive_messages where message_id={}",
                    q(&expired)
                ))
                .await?,
                "0"
            );

            for (kind, id) in [
                ("message", recent.as_str()),
                ("chat_room", alternate.as_str()),
                ("account", manager.as_str()),
            ] {
                assert_eq!(
                    db.sql(&format!(
                        "select private.deletion_selector(private.deletion_scope({},{}), 'private.chat_archive_messages') is not null",
                        q(kind),
                        q(id),
                    ))
                    .await?,
                    "t"
                );
            }

            assert_eq!(
                db.sql(
                    "select has_function_privilege('anon','public.export_chat_archive(uuid)','EXECUTE')
      or has_function_privilege('service_role','public.import_chat_archive(uuid,jsonb,uuid,boolean)','EXECUTE')
      or has_table_privilege('authenticated','private.chat_archive_messages','SELECT')"
                )
                .await?,
                "f"
            );

            rest_gate(&db, &learner, "export_chat_history", "POST", "public").await?;
            rest_gate(&db, &learner, "export_chat_archive", "GET", "public").await?;
            rest_gate(&db, &learner, "import_chat_archive", "POST", "public").await?;

            let err = rest_gate(&db, &learner, "import_chat_archive", "GET", "public")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rest_gate(&db, &learner, "read_chat_archive", "POST", "private")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = export_archive(&db, &learner, &course)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.actor(
                &manager,
                &format!("select public.set_course_chat_protection({},false,false,1)", q(&run)),
            )
            .await?;
            let link = qa::util::random_uuid();
            db.sql(&format!(
                "
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {link_q},{org_q},{mgr_q},gen_random_uuid(),
          luminovia_user_id,id,'accepted',clock_timestamp()+interval '1 day'
        from public.profiles where id={lrn_q};
      insert into private.company_participant_memberships
        (organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values ({org_q},{lrn_q},'active',{link_q},{mgr_q},clock_timestamp());
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values ({run_q},{lrn_q},'enrolled',{mgr_q});
      insert into public.chat_members(room_id,user_id) values ({course_q},{lrn_q}) on conflict do nothing;
      insert into public.messages(room_id,sender_id,client_id,request_hash,body)
        values ({course_q},{mgr_q},gen_random_uuid(),'fixture','Available to the enrolled learner');
    ",
                link_q = q(&link),
                org_q = q(&organisation),
                mgr_q = q(&manager),
                lrn_q = q(&learner),
                run_q = q(&run),
                course_q = q(&course),
            ))
            .await?;

            let learner_file = export_archive(&db, &learner, &course).await?;
            let learner_archive = import_archive(
                &db,
                &learner_file,
                &learner,
                &course,
                &qa::util::random_uuid(),
                true,
            )
            .await?;
            let learner_archive_id = learner_archive["archive_id"]
                .as_str()
                .ok_or("missing learner_archive.archive_id")?;
            assert_eq!(
                read_archive(&db, learner_archive_id, &learner, &course, None).await?["messages"]
                    .as_array()
                    .ok_or("messages array")?
                    .len(),
                1
            );

            db.actor(
                &manager,
                &format!("select public.set_course_chat_protection({},false,true,2)", q(&run)),
            )
            .await?;
            let err = read_archive(&db, learner_archive_id, &learner, &course, None)
                .await
                .expect_err("expected PT403");
            assert!(err.matches("PT403"), "{err}");
            println!("PASS effective expiry and native pruning cascade, reviewed deletion scope, and restrictive grants");

            // Exactly five copies in the first room are allowed. Fetching one file
            // again must still be a successful idempotent retry at the quota boundary.
            let mut last_file = Value::Null;
            for _ in 0..4 {
                last_file = export_archive(&db, &manager, &room).await?;
                import_archive(
                    &db,
                    &last_file,
                    &manager,
                    &room,
                    &qa::util::random_uuid(),
                    true,
                )
                .await?;
            }
            let over_quota = export_archive(&db, &manager, &room).await?;
            let err = import_archive(
                &db,
                &over_quota,
                &manager,
                &room,
                &qa::util::random_uuid(),
                true,
            )
            .await
            .expect_err("expected PT429");
            assert!(err.matches("PT429"), "{err}");

            assert_eq!(
                import_archive(
                    &db,
                    &last_file,
                    &manager,
                    &room,
                    &qa::util::random_uuid(),
                    true,
                )
                .await?["duplicate"],
                true
            );

            let err = db
                .actor(
                    &manager,
                    &format!(
                        "select public.import_chat_archive({},
      jsonb_build_object('format','luminovia.chat.archive','version',1,'exported_at',now(),
        'room',jsonb_build_object('kind','topic'),'messages',jsonb_build_array(jsonb_build_object('body',repeat('x',8388608)))),
      gen_random_uuid())",
                        q(&room),
                    ),
                )
                .await
                .expect_err("expected 54000");
            assert!(err.matches("54000"), "{err}");

            db.sql(&format!(
                "insert into public.messages(room_id,sender_id,client_id,request_hash,body)
      select {},{},gen_random_uuid(),'fixture','Bound fixture ' || n from generate_series(1,1501) n",
                q(&room),
                q(&lecturer),
            ))
            .await?;

            let err = export_archive(&db, &manager, &room)
                .await
                .expect_err("expected 54000");
            assert!(err.matches("54000"), "{err}");

            assert_eq!(
                rpc_json(&db, &manager, &format!("export_chat_history({})", q(&room))).await?
                    ["messages"]
                    .as_array()
                    .ok_or("messages array")?
                    .len(),
                500
            );
            println!("PASS archive caps reject truncation, preserve legacy page export, and make retries safe at quota");

            Ok(())
        },
    )
    .await
    .expect("db_chat_archive failed");
}
