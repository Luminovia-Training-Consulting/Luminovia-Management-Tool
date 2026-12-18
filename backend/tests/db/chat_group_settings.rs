//! Ported from `scripts/chat-group-settings-db-tests.mjs`.
//! Chat permission and transaction tests on actual PostgreSQL, in a disposable DB.
//! Auth helpers are compatible stubs here; the separate chat-api-check uses real JWTs/realtime.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone, Copy)]
enum SqlArg<'a> {
    Bool(bool),
    Int(i64),
    Str(&'a str),
}

impl SqlArg<'_> {
    fn to_sql(self) -> String {
        match self {
            Self::Bool(b) => b.to_string(),
            Self::Int(n) => q(&n.to_string()),
            Self::Str(s) => q(s),
        }
    }
}

async fn rpc_value(
    db: &TestDatabase,
    id: &str,
    fn_name: &str,
    args: &[SqlArg<'_>],
) -> Result<String, QaError> {
    let formatted_args = args
        .iter()
        .map(|arg| arg.to_sql())
        .collect::<Vec<_>>()
        .join(",");
    db.actor(id, &format!("select public.{fn_name}({formatted_args})"))
        .await
}

async fn read_settings(db: &TestDatabase, id: &str, group: &str) -> Result<Value, QaError> {
    let raw = rpc_value(db, id, "chat_group_settings", &[SqlArg::Str(group)]).await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("chat_group_settings", 200, &val)?;
    Ok(val)
}

async fn update_settings(
    db: &TestDatabase,
    id: &str,
    group: &str,
    title: &str,
    description: &str,
    version: i64,
) -> Result<String, QaError> {
    rpc_value(
        db,
        id,
        "update_chat_group_settings",
        &[
            SqlArg::Str(group),
            SqlArg::Str(title),
            SqlArg::Str(description),
            SqlArg::Int(version),
        ],
    )
    .await
}

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_chat_group_settings() {
    if !qa::require_portal_test_mode("db_chat_group_settings") {
        return;
    }

    with_test_database(
        "chat_test",
        TestDatabaseOptions::default().verbose(false),
        |db| async move {
            let a = random_uuid();
            let b = random_uuid();
            let c = random_uuid();
            let admin = random_uuid();
            let participant = random_uuid();
            let outsider = random_uuid();

            let users_sql = [&a, &b, &c, &admin, &participant, &outsider]
                .iter()
                .map(|id| format!("({},now())", q(id)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id,email_confirmed_at) values {users_sql};\n\
                 insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'senior_lecturer'),({},'admin'),({},'participant'),({},'participant');\n\
                 update public.profiles set display_name=case id when {} then 'Fictional Alpha' when {} then 'Fictional Beta' else 'Fictional Other' end;",
                q(&a),
                q(&b),
                q(&c),
                q(&admin),
                q(&participant),
                q(&outsider),
                q(&a),
                q(&b),
            ))
            .await?;

            let group = db
                .actor(
                    &a,
                    &format!(
                        "select public.create_chat_group('Original',array[{}::uuid],'topic',null)",
                        q(&b),
                    ),
                )
                .await?;

            let mut checks: usize = 0;

            assert_eq!(
                update_settings(
                    &db,
                    &a,
                    &group,
                    "  New title  ",
                    "  Private description  ",
                    1
                )
                .await?,
                "2"
            );
            assert_eq!(
                read_settings(&db, &b, &group).await?,
                json!({
                    "title": "New title",
                    "description": "Private description",
                    "version": 2,
                })
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where action='chat.settings_updated' and resource_id={} and details::text like '%Private description%'",
                    q(&group),
                ))
                .await?,
                "0"
            );
            checks += 1;
            println!("PASS Owner edits and member reads group settings without audit text");

            assert_rejected(
                update_settings(&db, &b, &group, "Bad", "bad", 2).await,
                "denied",
            );
            assert_rejected(read_settings(&db, &admin, &group).await, "denied");
            assert_rejected(
                update_settings(&db, &admin, &group, "Bad", "bad", 2).await,
                "denied",
            );
            rpc_value(
                &db,
                &a,
                "manage_chat_member",
                &[SqlArg::Str(&group), SqlArg::Str(&b), SqlArg::Bool(true)],
            )
            .await?;
            assert_rejected(read_settings(&db, &b, &group).await, "denied");
            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&a)
            ))
            .await?;
            assert_rejected(
                update_settings(&db, &a, &group, "Bad", "bad", 2).await,
                "denied",
            );
            db.sql(&format!(
                "update public.profiles set active=true where id={}",
                q(&a)
            ))
            .await?;
            checks += 1;
            println!("PASS Foreign, nonowner, suspended and removed users are denied");

            assert_rejected(
                update_settings(&db, &a, &group, "Old", "overwrite", 1).await,
                "changed",
            );
            assert_rejected(
                update_settings(&db, &a, &group, "   ", "bad", 2).await,
                "Invalid",
            );
            assert_eq!(
                read_settings(&db, &a, &group).await?,
                json!({
                    "title": "New title",
                    "description": "Private description",
                    "version": 2,
                })
            );
            checks += 1;
            println!("PASS Version conflict and invalid values preserve previous data");

            let (first_attempt, second_attempt) = tokio::join!(
                update_settings(&db, &a, &group, "First", "one", 2),
                update_settings(&db, &a, &group, "Second", "two", 2),
            );
            let attempts = [first_attempt, second_attempt];
            assert_eq!(attempts.iter().filter(|res| res.is_ok()).count(), 1);
            assert_eq!(attempts.iter().filter(|res| res.is_err()).count(), 1);
            checks += 1;
            println!("PASS Parallel edits with one revision have exactly one winner");

            assert_rejected(
                db.sql(&format!(
                    "set role anon;select public.chat_group_settings({})",
                    q(&group)
                ))
                .await,
                "permission denied",
            );
            checks += 1;
            println!("PASS Anonymous cannot execute settings RPC");

            println!("{checks} group settings SQL checks passed");
            Ok(())
        },
    )
    .await
    .expect("db_chat_group_settings failed");
}
