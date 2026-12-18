//! Ported from `scripts/chat-message-documents-db-tests.mjs`.
//! Message-only upload authorization on actual PostgreSQL in a UUID database.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn visible(db: &TestDatabase, who: &str, id: &str) -> Result<i64, QaError> {
    let raw = db
        .actor(
            who,
            &format!(
                "select count(*)
                 from public.documents
                 where id = {}",
                q(id),
            ),
        )
        .await?;
    Ok(raw
        .trim()
        .parse::<i64>()
        .map_err(|e| QaError::new(e.to_string()))?)
}

#[tokio::test]
async fn db_chat_message_documents() {
    if !qa::require_portal_test_mode("db_chat_message_documents") {
        return;
    }

    with_default_test_database("message_documents", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let outsider = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values ({},'owner@example.invalid'),({},'peer@example.invalid'),({},'outsider@example.invalid');
    insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'lecturer');",
            q(&owner),
            q(&peer),
            q(&outsider),
            q(&owner),
            q(&peer),
            q(&outsider),
        ))
        .await?;

        let room = db
            .actor(
                &owner,
                &format!(
                    "select public.create_chat_group('Fictional group',array[{}]::uuid[],'topic')",
                    q(&peer),
                ),
            )
            .await?;

        let definition = db
            .sql("select pg_get_functiondef('private.reserve_message_document(text,text,bigint,uuid,uuid)'::regprocedure)")
            .await?;
        let global_idx = definition
            .find("documents-global-quota")
            .expect("documents-global-quota in reserve_message_document");
        let actor_idx = definition
            .find("'documents:'")
            .expect("'documents:' in reserve_message_document");
        assert!(
            global_idx < actor_idx,
            "global quota lock must precede actor lock"
        );

        let reserve_parallel = |index: usize| {
            let db = db.clone();
            let owner = owner.clone();
            let room = room.clone();
            async move {
                let unique = random_uuid();
                let call = if index.is_multiple_of(2) {
                    format!(
                        "public.reserve_message_document('parallel.txt','text/plain',10,{},{})",
                        q(&room),
                        q(&unique),
                    )
                } else {
                    format!(
                        "public.reserve_document('parallel.txt','text/plain',10,'room','chat',{},null,{},null,null)",
                        q(&room),
                        q(&unique),
                    )
                };
                db.actor_json(&owner, &format!("set local statement_timeout='10s';select {call}"))
                    .await
            }
        };
        let (r0, r1, r2, r3) = tokio::join!(
            reserve_parallel(0),
            reserve_parallel(1),
            reserve_parallel(2),
            reserve_parallel(3),
        );
        let reservations: Vec<Value> = vec![r0?, r1?, r2?, r3?];
        let unique_doc_ids: BTreeSet<&str> = reservations
            .iter()
            .filter_map(|x| x["document_id"].as_str())
            .collect();
        assert_eq!(unique_doc_ids.len(), 4);

        let key = random_uuid();
        let reserve = || {
            let db = db.clone();
            let owner = owner.clone();
            let room = room.clone();
            let key = key.clone();
            async move {
                db.actor_json(
                    &owner,
                    &format!(
                        "select public.reserve_message_document('lesson.txt','text/plain',10,{},{})",
                        q(&room),
                        q(&key),
                    ),
                )
                .await
            }
        };
        let doc = reserve().await?;
        assert_eq!(reserve().await?, doc);

        let doc_id = doc["document_id"].as_str().expect("document_id").to_owned();
        let doc_version_id = doc["version_id"].as_str().expect("version_id").to_owned();

        assert_eq!(visible(&db, &owner, &doc_id).await?, 1);
        assert_eq!(visible(&db, &peer, &doc_id).await?, 0);
        assert_eq!(visible(&db, &outsider, &doc_id).await?, 0);

        db.sql(&format!(
            "update public.document_versions
         set status='clean',
             sha256=repeat('a', 64)
         where id = {};
        update public.documents
        set status='clean'
        where id = {};",
            q(&doc_version_id),
            q(&doc_id),
        ))
        .await?;

        let send = || {
            let db = db.clone();
            let owner = owner.clone();
            let room = room.clone();
            let doc_id = doc_id.clone();
            async move {
                db.actor(
                    &owner,
                    &format!(
                        "select public.send_message({},'Attachment',{},{})",
                        q(&room),
                        q(&random_uuid()),
                        q(&doc_id),
                    ),
                )
                .await
            }
        };
        let one = send().await?;
        let two = send().await?;
        assert_eq!(visible(&db, &peer, &doc_id).await?, 1);
        assert_eq!(
            db.actor(
                &peer,
                &format!(
                    "select count(*)
             from public.document_versions
             where document_id = {}",
                    q(&doc_id),
                ),
            )
            .await?,
            "1"
        );

        db.actor(&owner, &format!("select public.delete_message({})", q(&one)))
            .await?;
        assert_eq!(
            visible(&db, &peer, &doc_id).await?,
            1,
            "second live message must retain access"
        );
        db.actor(&owner, &format!("select public.delete_message({})", q(&two)))
            .await?;
        assert_eq!(
            visible(&db, &peer, &doc_id).await?,
            0,
            "last deleted reference revokes peer"
        );
        assert_eq!(
            db.actor(
                &peer,
                &format!(
                    "select count(*)
             from public.document_versions
             where document_id = {}",
                    q(&doc_id),
                ),
            )
            .await?,
            "0"
        );
        assert_eq!(
            visible(&db, &owner, &doc_id).await?,
            1,
            "owner retains their file while a member"
        );

        let shared_key = random_uuid();
        let shared = db
            .actor_json(
                &owner,
                &format!(
                    "select public.reserve_document('shared.txt','text/plain',10,'room','chat',{},null,{},null,null)",
                    q(&room),
                    q(&shared_key),
                ),
            )
            .await?;
        let shared_id = shared["document_id"]
            .as_str()
            .expect("shared document_id")
            .to_owned();
        let shared_version_id = shared["version_id"]
            .as_str()
            .expect("shared version_id")
            .to_owned();

        assert_eq!(
            visible(&db, &peer, &shared_id).await?,
            1,
            "legacy room sharing is unchanged"
        );
        assert_rejects(
            db.actor(
                &owner,
                &format!(
                    "select public.reserve_message_document('shared.txt','text/plain',10,{},{})",
                    q(&room),
                    q(&shared_key),
                ),
            )
            .await,
            "scope conflict",
        );

        let concurrent_message = send().await?;
        let delete_sql = format!("select public.delete_message({})", q(&concurrent_message));
        let (del_res, concurrent_new_res) = tokio::join!(
            db.actor(&owner, &delete_sql),
            send(),
        );
        del_res?;
        let concurrent_new = concurrent_new_res?;
        assert!(!concurrent_new.is_empty());
        assert_eq!(
            visible(&db, &peer, &doc_id).await?,
            1,
            "concurrent re-send remains a live reference"
        );
        db.actor(
            &owner,
            &format!("select public.delete_message({})", q(&concurrent_new)),
        )
        .await?;
        assert_eq!(visible(&db, &peer, &doc_id).await?, 0);

        let job = random_uuid();
        db.sql(&format!(
            "insert into public.jobs(id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)
               values ({job}, 'Fictional course', 'Fictional organisation', 'online', 'published', 100, 'EUR', 'fixed_total', 100, 'Fictional terms');
    update public.chat_rooms
    set kind='lecturer_course',
        job_id={job}
    where id = {room};
    update public.document_versions
    set status='clean',
        sha256=repeat('b', 64)
    where id = {shared_ver};
    update public.documents
    set status='clean'
    where id = {shared_doc};",
            job = q(&job),
            room = q(&room),
            shared_ver = q(&shared_version_id),
            shared_doc = q(&shared_id),
        ))
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select private.readiness_material_access_before_message_scope({},{},{})",
                q(&doc_id),
                q(&owner),
                q(&job),
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.readiness_material_access({},{},{})",
                q(&doc_id),
                q(&owner),
                q(&job),
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.readiness_material_access({},{},{})",
                q(&shared_id),
                q(&owner),
                q(&job),
            ))
            .await?,
            "t"
        );

        db.actor(
            &owner,
            &format!(
                "select public.manage_chat_member({},{},true)",
                q(&room),
                q(&peer),
            ),
        )
        .await?;
        assert_eq!(visible(&db, &peer, &shared_id).await?, 0);
        assert_eq!(visible(&db, &peer, &doc_id).await?, 0);

        println!(
            "PASS message-only drafts, idempotency, live reference, deleted reference, legacy sharing and revocation"
        );
        Ok(())
    })
    .await
    .expect("db_chat_message_documents failed");
}
