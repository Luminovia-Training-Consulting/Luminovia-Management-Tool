//! Ported from `scripts/wiki-attachments-db-tests.mjs`.
//! Wiki attachment version and access tests against an isolated real PostgreSQL database.

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    contracts::ContractValidator,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn actor_json_aal(
    db: &TestDatabase,
    who: &str,
    aal: &str,
    stmt: &str,
) -> Result<Value, QaError> {
    let raw = db.actor_with_aal(who, aal, stmt).await?;
    Ok(serde_json::from_str(&raw)?)
}

#[allow(clippy::too_many_arguments)]
async fn save_wiki_page(
    db: &TestDatabase,
    who: &str,
    category: &str,
    content_q: &str,
    id: Option<&str>,
    version: Option<i64>,
    status: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let id_sql = id.map(q).unwrap_or_else(|| "null".to_owned());
    let ver_sql = version
        .map(|v| v.to_string())
        .unwrap_or_else(|| "null".to_owned());
    actor_json_aal(
        db,
        who,
        aal,
        &format!(
            "select public.save_wiki_page({id_sql},'Fictional article','de',{},{content_q}::jsonb,{},{ver_sql})",
            q(category),
            q(status),
        ),
    )
    .await
}

async fn make_doc(db: &TestDatabase, who: &str, kind: &str) -> Result<(String, String), QaError> {
    let id = random_uuid();
    let v = random_uuid();
    let key = random_uuid();
    let object_path = format!("fixture/{v}");
    db.sql(&format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\
         values({},{},{},'personal',{},'fictional.txt','text/plain',10,'clean',{});\
         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\
         values({},{},{},{},1,{},'fictional.txt','text/plain',10,'clean',repeat('a',64));\
         update public.documents set current_version_id={} where id={}",
        q(&id),
        q(who),
        q(who),
        q(kind),
        q(&key),
        q(&v),
        q(&id),
        q(who),
        q(&key),
        q(&object_path),
        q(&v),
        q(&id),
    ))
    .await?;
    Ok((id, v))
}

async fn manage_wiki_attachment(
    db: &TestDatabase,
    who: &str,
    page: &str,
    version: &str,
    rev: i64,
    remove: bool,
    aal: &str,
) -> Result<String, QaError> {
    db.actor_with_aal(
        who,
        aal,
        &format!(
            "select public.manage_wiki_attachment({},{rev},{},{remove})",
            q(page),
            q(version),
        ),
    )
    .await
}

async fn list_wiki_attachments(
    db: &TestDatabase,
    who: &str,
    page: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let val = actor_json_aal(
        db,
        who,
        aal,
        &format!("select public.wiki_attachments({})", q(page)),
    )
    .await?;
    ContractValidator::portal().validate_rpc_response("wiki_attachments", 200, &val)?;
    Ok(val)
}

#[tokio::test]
async fn db_wiki_attachments() {
    if !qa::require_portal_test_mode("db_wiki_attachments") {
        return;
    }

    with_default_test_database("wiki_attachments", |db| async move {
        let author = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let learner = random_uuid();
        let contributor = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values\
             ({},'author@example.invalid'),\
             ({},'peer@example.invalid'),\
             ({},'admin@example.invalid'),\
             ({},'learner@example.invalid'),\
             ({},'contributor@example.invalid');\
             insert into public.user_roles(user_id,role) values\
             ({},'lecturer'),({},'lecturer'),({},'admin'),({},'participant'),({},'management')",
            q(&author),
            q(&peer),
            q(&admin),
            q(&learner),
            q(&contributor),
            q(&author),
            q(&peer),
            q(&admin),
            q(&learner),
            q(&contributor),
        ))
        .await?;

        let category = db
            .sql("select id from public.knowledge_categories where kind='wiki' limit 1")
            .await?;
        let content_q = q(&json!({
            "type": "doc",
            "content": [
                {
                    "type": "paragraph",
                    "content": [{ "type": "text", "text": "Fictional lesson" }],
                }
            ],
        })
        .to_string());

        let page = save_wiki_page(&db, &author, &category, &content_q, None, None, "draft", "aal1")
            .await?["page_id"]
            .as_str()
            .expect("page_id")
            .to_owned();

        let own = make_doc(&db, &author, "material").await?;
        let foreign = make_doc(&db, &peer, "material").await?;
        let contract = make_doc(&db, &author, "contract").await?;

        assert_rejects_with(
            list_wiki_attachments(&db, &peer, &page, "aal1").await,
            "42501",
        );
        assert_rejects_with(
            manage_wiki_attachment(&db, &author, &page, &foreign.1, 1, false, "aal1").await,
            "42501",
        );
        assert_rejects_with(
            manage_wiki_attachment(&db, &author, &page, &contract.1, 1, false, "aal1").await,
            "42501",
        );
        assert_rejects_with(
            manage_wiki_attachment(&db, &peer, &page, &own.1, 1, false, "aal1").await,
            "42501",
        );
        manage_wiki_attachment(&db, &author, &page, &own.1, 1, false, "aal1").await?;

        let draft_list = list_wiki_attachments(&db, &author, &page, "aal1").await?;
        let draft = &draft_list[0];
        assert_eq!(draft["version_id"], own.1);
        assert_eq!(
            db.actor(
                &peer,
                &format!("select count(*) from public.documents where id={}", q(&own.0)),
            )
            .await?,
            "0"
        );
        let draft_id = draft["id"].as_str().expect("draft.id");
        assert_rejects_with(
            db.actor(
                &peer,
                &format!("select public.wiki_attachment_access({})", q(draft_id)),
            )
            .await,
            "42501",
        );

        let published = save_wiki_page(
            &db,
            &admin,
            &category,
            &content_q,
            Some(&page),
            Some(1),
            "published",
            "aal2",
        )
        .await?;
        assert_eq!(published["version"], 2);

        let shared_list = list_wiki_attachments(&db, &peer, &page, "aal1").await?;
        let shared = &shared_list[0];
        assert_eq!(shared["version_id"], own.1);
        let shared_id = shared["id"].as_str().expect("shared.id");

        let allowed_access = db
            .actor_json(
                &peer,
                &format!("select public.wiki_attachment_access({})", q(shared_id)),
            )
            .await?;
        assert_eq!(allowed_access["version_id"], own.1);
        assert!(
            !allowed_access
                .as_object()
                .expect("allowed_access object")
                .contains_key("object_path"),
            "wiki readers never receive the underlying storage path"
        );
        assert_rejects_with(
            db.actor(
                &peer,
                &format!(
                    "select public.wiki_attachment_storage_path({},{})",
                    q(shared_id),
                    q(&own.1),
                ),
            )
            .await,
            "42501",
        );
        assert_eq!(
            db.sql(&format!(
                "begin;set local role service_role;select public.wiki_attachment_storage_path({},{});commit",
                q(shared_id),
                q(&own.1),
            ))
            .await?,
            format!("fixture/{}", own.1)
        );
        assert_eq!(
            db.sql(&format!(
                "begin;set local role service_role;select coalesce(public.wiki_attachment_storage_path({},{}),'denied');commit",
                q(shared_id),
                q(&foreign.1),
            ))
            .await?,
            "denied"
        );
        assert_eq!(
            db.actor(
                &peer,
                &format!("select count(*) from public.documents where id={}", q(&own.0)),
            )
            .await?,
            "0"
        );

        assert_rejects_with(
            list_wiki_attachments(&db, &learner, &page, "aal1").await,
            "42501",
        );
        assert_rejects_with(
            manage_wiki_attachment(&db, &author, &page, &own.1, 2, true, "aal1").await,
            "40001",
        );

        let next = save_wiki_page(
            &db,
            &author,
            &category,
            &content_q,
            Some(&page),
            Some(2),
            "draft",
            "aal1",
        )
        .await?;
        assert_eq!(next["version"], 3);
        manage_wiki_attachment(&db, &author, &page, &own.1, 3, true, "aal1").await?;
        assert_eq!(
            list_wiki_attachments(&db, &author, &page, "aal1").await?,
            json!([])
        );
        assert_eq!(
            list_wiki_attachments(&db, &peer, &page, "aal1").await?[0]["version_id"],
            own.1
        );

        // Simultaneous publication and attachment edits serialize on the page row:
        // the link is copied into the published revision if and only if its add won.
        let (addition, publication) = tokio::join!(
            manage_wiki_attachment(&db, &author, &page, &own.1, 3, false, "aal1"),
            save_wiki_page(
                &db,
                &admin,
                &category,
                &content_q,
                Some(&page),
                Some(3),
                "published",
                "aal2",
            ),
        );
        assert!(
            publication.is_ok(),
            "concurrent publication must succeed: {publication:?}"
        );
        if let Err(ref err) = addition {
            assert!(
                err.matches("40001"),
                "expected 40001 on addition race loss, got: {err}"
            );
        }
        let after_race = list_wiki_attachments(&db, &peer, &page, "aal1").await?;
        assert_eq!(
            after_race
                .as_array()
                .expect("after_race array")
                .iter()
                .any(|item| item["version_id"] == own.1),
            addition.is_ok()
        );

        assert_rejects_with(
            db.actor(&peer, "select * from private.wiki_revision_attachments")
                .await,
            "42501",
        );

        let deletion = db
            .sql_json(&format!(
                "select private.deletion_scope('wiki_page',{})",
                q(&page),
            ))
            .await?;
        assert!(
            deletion
                .as_array()
                .expect("deletion array")
                .iter()
                .any(|entry| entry["table"] == "private.wiki_revision_attachments")
        );

        // A manager who contributed an attachment is not the article owner. Their
        // account must remain a protected blocker, never a cascade into that page.
        let other_page =
            save_wiki_page(&db, &author, &category, &content_q, None, None, "draft", "aal1")
                .await?["page_id"]
                .as_str()
                .expect("other_page id")
                .to_owned();
        let contributed = make_doc(&db, &contributor, "material").await?;
        manage_wiki_attachment(
            &db,
            &contributor,
            &other_page,
            &contributed.1,
            1,
            false,
            "aal2",
        )
        .await?;
        save_wiki_page(
            &db,
            &admin,
            &category,
            &content_q,
            Some(&other_page),
            Some(1),
            "published",
            "aal2",
        )
        .await?;

        let published_before = db
            .sql(&format!(
                "select row_to_json(p)::text from public.wiki_pages p where p.id={}",
                q(&other_page),
            ))
            .await?;
        let attachments_before = db
            .sql(&format!(
                "select json_agg(to_jsonb(a) order by revision,id)::text from private.wiki_revision_attachments a where page_id={}",
                q(&other_page),
            ))
            .await?;
        let plan = actor_json_aal(
            &db,
            &admin,
            "aal2",
            &format!("select public.deletion_preview('account',{})", q(&contributor)),
        )
        .await?;
        assert_eq!(plan["can_confirm"], false, "{plan}");
        assert!(
            plan["blockers"]
                .as_array()
                .expect("blockers array")
                .iter()
                .any(|item| {
                    item["kind"] == "private.wiki_revision_attachments"
                        && item["count"].as_i64().unwrap_or(0) > 0
                })
        );
        let plan_id = plan["plan_id"].as_str().expect("plan_id");
        assert_rejects_with(
            db.actor_with_aal(
                &admin,
                "aal2",
                &format!(
                    "select public.deletion_confirm({},{},'DELETE')",
                    q(plan_id),
                    q(&random_uuid()),
                ),
            )
            .await,
            "23503",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.deletion_operations where plan_id={}",
                q(plan_id),
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select row_to_json(p)::text from public.wiki_pages p where p.id={}",
                q(&other_page),
            ))
            .await?,
            published_before
        );
        assert_eq!(
            db.sql(&format!(
                "select json_agg(to_jsonb(a) order by revision,id)::text from private.wiki_revision_attachments a where page_id={}",
                q(&other_page),
            ))
            .await?,
            attachments_before
        );
        assert_rejects_with(
            db.sql(&format!(
                "delete from public.profiles where id={}",
                q(&contributor),
            ))
            .await,
            "foreign key",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.wiki_pages where id={} and published_version=2",
                q(&other_page),
            ))
            .await?,
            "1"
        );

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&peer),
        ))
        .await?;
        assert_rejects_with(
            list_wiki_attachments(&db, &peer, &page, "aal1").await,
            "42501",
        );

        println!(
            "PASS wiki draft/published immutable shares, exact versions, private source ACL, role/MFA and deletion scope"
        );
        Ok(())
    })
    .await
    .expect("db_wiki_attachments failed");
}
