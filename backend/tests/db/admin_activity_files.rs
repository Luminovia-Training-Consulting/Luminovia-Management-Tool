//! Ported from `scripts/admin-activity-files-db-tests.mjs`.
//! Isolated database proof for file activity receipts, without exposing any file content.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_admin_activity_files() {
    if !qa::require_portal_test_mode("db_admin_activity_files") {
        return;
    }

    with_default_test_database("admin_activity_files", |db| async move {
        let uploader = random_uuid();
        let regular = random_uuid();
        let confidential = random_uuid();
        let rejected = random_uuid();
        let resource = random_uuid();
        let room = random_uuid();

        let docs = [regular.clone(), confidential.clone(), rejected.clone()];
        let versions: BTreeMap<String, String> =
            docs.iter().map(|id| (id.clone(), random_uuid())).collect();

        db.sql(&format!(
            "
            insert into auth.users(id,email) values ({},'fictional-file-owner@example.invalid');
            insert into public.user_roles(user_id,role) values ({},'lecturer');
            insert into public.chat_rooms(id,kind,dm_key)
              values({},'dm',{});
            ",
            q(&uploader),
            q(&uploader),
            q(&room),
            q(&random_uuid()),
        ))
        .await?;

        for doc in &docs {
            let private_chat = doc == &confidential;
            let version_id = &versions[doc];
            let scope = if private_chat { "room" } else { "personal" };
            let kind = if private_chat { "chat" } else { "material" };
            let room_sql = if private_chat {
                q(&room)
            } else {
                "null".to_owned()
            };
            db.sql(&format!(
                "
                insert into public.documents(id,owner_id,uploaded_by,scope,kind,room_id,original_name,mime_type,size_bytes,client_id)
                values({},{},{},{},
                  {},{},
                  'Private filename.pdf','application/pdf',5,{});
                insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes)
                values({},{},{},{},1,
                  {},'Private filename.pdf','application/pdf',5);
                update public.documents set current_version_id={} where id={};
                ",
                q(doc),
                q(&uploader),
                q(&uploader),
                q(scope),
                q(kind),
                room_sql,
                q(&random_uuid()),
                q(version_id),
                q(doc),
                q(&uploader),
                q(&random_uuid()),
                q(&format!("private/{doc}")),
                q(version_id),
                q(doc),
            ))
            .await?;
        }

        let receipt_rows = {
            let db = db.clone();
            move || {
                let db = db.clone();
                async move {
                    db.sql_json(
                        "
                        select coalesce(jsonb_agg(jsonb_build_object('actor',actor_id,'action',action,'resource',resource_id)
                          order by action,resource_id),'[]') from private.administration_activity
                          where action in ('document.uploaded','document.file_downloaded')
                        ",
                    )
                    .await
                }
            }
        };

        assert_eq!(
            receipt_rows().await?,
            json!([]),
            "A reservation does not count as an upload"
        );

        let publish = |doc: &str, status: &str| {
            format!(
                "
                update public.document_versions set status={},sha256=repeat('a',64),scanner_version='Fictional scanner'
                where id={}
                ",
                q(status),
                q(&versions[doc]),
            )
        };

        db.sql(&format!("begin; {}; rollback;", publish(&regular, "clean")))
            .await?;
        assert_eq!(
            receipt_rows().await?,
            json!([]),
            "The upload receipt rolls back with publication"
        );

        db.sql(&format!(
            "{}; {}; {}; {};",
            publish(&regular, "clean"),
            publish(&regular, "clean"),
            publish(&confidential, "clean"),
            publish(&rejected, "rejected"),
        ))
        .await?;

        let uploaded = json!({
            "actor": uploader,
            "action": "document.uploaded",
            "resource": regular,
        });
        assert_eq!(
            receipt_rows().await?,
            Value::Array(vec![uploaded.clone()]),
            "Only a verified publication outside chat is recorded, exactly once"
        );

        let record = format!(
            "select public.record_admin_file_download({},{})",
            q(&uploader),
            q(&resource),
        );
        let err = db
            .actor(&uploader, &record)
            .await
            .expect_err("expected 42501 for uploader");
        assert!(err.matches("42501"), "{err}");

        let err = db
            .sql(&format!("begin; set local role anon; {record}; rollback;"))
            .await
            .expect_err("expected 42501 for anon");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "begin; set local role service_role; {record}; commit;"
        ))
        .await?;

        assert_eq!(
            receipt_rows().await?,
            json!([
                {
                    "actor": uploader,
                    "action": "document.file_downloaded",
                    "resource": resource,
                },
                uploaded,
            ])
        );

        assert_eq!(
            db.sql(
                "select count(*) from public.audit_events where action in ('document.uploaded','document.file_downloaded')",
            )
            .await?,
            "0",
            "The 30-day transfer journal does not duplicate immutable business receipts"
        );

        println!(
            "PASS file publication and worker-only download receipts stay in the private activity journal"
        );
        Ok(())
    })
    .await
    .expect("db_admin_activity_files failed");
}
