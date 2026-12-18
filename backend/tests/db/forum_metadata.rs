//! Ported from `scripts/forum-metadata-db-tests.mjs`.
//! Forum metadata authorization, validation, concurrent conflicts and preserved thread state.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone, Copy)]
enum RpcArg<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Str(&'a str),
}

impl RpcArg<'_> {
    fn to_sql(self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(value) => value.to_string(),
            Self::Int(value) => value.to_string(),
            Self::Str(value) => q(value),
        }
    }
}

async fn call(
    db: &TestDatabase,
    who: &str,
    fn_name: &str,
    args: &[RpcArg<'_>],
) -> Result<String, QaError> {
    let formatted_args = args
        .iter()
        .map(|arg| arg.to_sql())
        .collect::<Vec<_>>()
        .join(",");
    db.actor(who, &format!("select public.{fn_name}({formatted_args})"))
        .await
}

async fn edit_metadata(
    db: &TestDatabase,
    who: &str,
    thread: &str,
    title: &str,
    category: &str,
    version: i64,
) -> Result<String, QaError> {
    call(
        db,
        who,
        "edit_forum_thread_metadata",
        &[
            RpcArg::Str(thread),
            RpcArg::Str(title),
            RpcArg::Str(category),
            RpcArg::Int(version),
        ],
    )
    .await
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[tokio::test]
async fn db_forum_metadata() {
    if !qa::require_portal_test_mode("db_forum_metadata") {
        return;
    }

    with_default_test_database("forum_metadata", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id)\n         values ('{owner}'),\n                ('{peer}'),\n                ('{admin}');\n        insert into public.user_roles(user_id, role)\n        values ('{owner}', 'lecturer'),\n               ('{peer}', 'senior_lecturer'),\n               ('{admin}', 'admin');",
        ))
        .await?;

        let categories = db
            .actor_json(
                &owner,
                "select json_agg(x) from public.knowledge_categories('forum') x",
            )
            .await?;
        let cat = categories[0]["id"]
            .as_str()
            .expect("forum category id")
            .to_owned();

        let wiki_categories = db
            .actor_json(
                &owner,
                "select json_agg(x) from public.knowledge_categories('wiki') x",
            )
            .await?;
        let wiki = wiki_categories[0]["id"]
            .as_str()
            .expect("wiki category id")
            .to_owned();

        let doc = json!({
            "type": "doc",
            "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "Question" }] },
            ],
        })
        .to_string();

        let thread = call(
            &db,
            &owner,
            "create_forum_thread",
            &[
                RpcArg::Str(&cat),
                RpcArg::Str("Original"),
                RpcArg::Str(&doc),
            ],
        )
        .await?;

        let post_id = random_uuid();
        let reply = call(
            &db,
            &peer,
            "add_forum_post",
            &[
                RpcArg::Str(&thread),
                RpcArg::Str(&doc),
                RpcArg::Str(&post_id),
            ],
        )
        .await?;
        call(
            &db,
            &owner,
            "accept_forum_answer",
            &[RpcArg::Str(&thread), RpcArg::Str(&reply)],
        )
        .await?;
        call(
            &db,
            &peer,
            "subscribe_forum_thread",
            &[RpcArg::Str(&thread), RpcArg::Bool(true)],
        )
        .await?;

        assert_err_matches(
            edit_metadata(&db, &peer, &thread, "Forbidden", &cat, 1).await,
            "42501",
        );
        assert_eq!(
            edit_metadata(&db, &admin, &thread, "Admin edit", &cat, 1).await?,
            "2"
        );
        assert_err_matches(edit_metadata(&db, &owner, &thread, "", &cat, 1).await, "22023");
        assert_err_matches(
            edit_metadata(&db, &owner, &thread, "Wrong category", &wiki, 1).await,
            "22023",
        );
        assert_eq!(
            edit_metadata(&db, &owner, &thread, "  Revised  ", &cat, 2).await?,
            "3"
        );
        assert_err_matches(
            edit_metadata(&db, &owner, &thread, "Stale", &cat, 2).await,
            "40001",
        );

        let (r1, r2) = tokio::join!(
            edit_metadata(&db, &owner, &thread, "Concurrent A", &cat, 3),
            edit_metadata(&db, &owner, &thread, "Concurrent B", &cat, 3),
        );
        let race = [r1, r2];
        assert_eq!(race.iter().filter(|r| r.is_ok()).count(), 1);
        let rejected = race
            .iter()
            .find_map(|r| r.as_ref().err())
            .expect("expected one concurrent conflict");
        assert!(rejected.matches("40001"), "expected 40001, got: {rejected}");

        let before: Value =
            serde_json::from_str(&call(&db, &owner, "forum_thread", &[RpcArg::Str(&thread)]).await?)?;
        assert_eq!(before["metadata_version"], 4);
        assert_eq!(before["accepted_post_id"], reply.as_str());

        call(
            &db,
            &admin,
            "moderate_forum_thread",
            &[
                RpcArg::Str(&thread),
                RpcArg::Bool(true),
                RpcArg::Bool(true),
                RpcArg::Null,
            ],
        )
        .await?;
        assert_err_matches(
            edit_metadata(&db, &owner, &thread, "Locked", &cat, 4).await,
            "42501",
        );
        assert_eq!(
            edit_metadata(&db, &admin, &thread, "Moderator", &cat, 4).await?,
            "5"
        );

        let after: Value =
            serde_json::from_str(&call(&db, &owner, "forum_thread", &[RpcArg::Str(&thread)]).await?)?;
        assert_eq!(after["accepted_post_id"], reply.as_str());
        assert_eq!(after["locked"], true);
        assert_eq!(after["pinned"], true);

        assert_eq!(
            db.sql(&format!(
                "select count(*)\n             from public.forum_posts\n             where thread_id = '{thread}'"
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*)\n             from public.forum_subscriptions\n             where thread_id = '{thread}'\n               and user_id = '{peer}'"
            ))
            .await?,
            "1"
        );

        db.sql(&format!(
            "update public.profiles\n               set active= false\n               where id = '{owner}'"
        ))
        .await?;
        assert_err_matches(
            edit_metadata(&db, &owner, &thread, "Suspended", &cat, 4).await,
            "42501",
        );
        assert_err_matches(
            db.sql(&format!(
                "set role anon; select public.edit_forum_thread_metadata('{thread}','x','{cat}',4)"
            ))
            .await,
            "permission denied",
        );

        println!(
            "PASS forum metadata authorization, validation, concurrent conflicts and preserved thread state"
        );
        Ok(())
    })
    .await
    .expect("db_forum_metadata failed");
}
