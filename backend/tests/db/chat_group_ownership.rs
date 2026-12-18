//! Ported from `scripts/chat-group-ownership-db-tests.mjs`.
//! Verifies topic group ownership transfer, departure permissions, concurrent
//! transfer/leave serialization, and DM/anon rejections.

use std::sync::Arc;

use crate::qa;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};

enum SqlArg<'a> {
    Null,
    Text(&'a str),
}

async fn call_value(
    db: &Arc<TestDatabase>,
    id: &str,
    fn_name: &str,
    args: &[SqlArg<'_>],
) -> Result<String, qa::QaError> {
    let rendered = args
        .iter()
        .map(|arg| match arg {
            SqlArg::Null => "null".to_owned(),
            SqlArg::Text(s) => q(s),
        })
        .collect::<Vec<_>>()
        .join(",");
    db.actor(id, &format!("select public.{fn_name}({rendered})"))
        .await
}

fn assert_err_matches(res: Result<String, qa::QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL error");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got {err}"
    );
}

#[tokio::test]
async fn db_chat_group_ownership() {
    if !qa::require_portal_test_mode("db_chat_group_ownership") {
        return;
    }

    with_test_database(
        "chat_test",
        TestDatabaseOptions::default().verbose(false),
        |db| async move {
            let a = qa::util::random_uuid();
            let b = qa::util::random_uuid();
            let c = qa::util::random_uuid();
            let admin = qa::util::random_uuid();
            let participant = qa::util::random_uuid();
            let outsider = qa::util::random_uuid();
            let mut checks = 0_usize;

            let user_values = [&a, &b, &c, &admin, &participant, &outsider]
                .into_iter()
                .map(|id| format!("('{id}',now())"))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into auth.users(id,email_confirmed_at) values {user_values};\n \
                 insert into public.user_roles(user_id,role) values('{a}','lecturer'),('{b}','lecturer'),('{c}','senior_lecturer'),('{admin}','admin'),('{participant}','participant'),('{outsider}','participant');\n \
                 update public.profiles set display_name=case id when '{a}' then 'Fictional Alpha' when '{b}' then 'Fictional Beta' else 'Fictional Other' end;",
            ))
            .await?;

            let group = db
                .actor(
                    &a,
                    &format!(
                        "select public.create_chat_group('Original',array['{b}'::uuid,'{c}'::uuid],'topic',null)"
                    ),
                )
                .await?;

            // Case 1: Only owner can transfer to a current active member; owner cannot leave
            assert_err_matches(
                call_value(&db, &a, "leave_topic_group", &[SqlArg::Text(&group)]).await,
                "Transfer ownership",
            );
            assert_err_matches(
                call_value(
                    &db,
                    &b,
                    "transfer_topic_group_owner",
                    &[SqlArg::Text(&group), SqlArg::Text(&c)],
                )
                .await,
                "denied",
            );
            assert_err_matches(
                call_value(
                    &db,
                    &admin,
                    "transfer_topic_group_owner",
                    &[SqlArg::Text(&group), SqlArg::Text(&c)],
                )
                .await,
                "denied",
            );
            assert_err_matches(
                call_value(
                    &db,
                    &a,
                    "transfer_topic_group_owner",
                    &[SqlArg::Text(&group), SqlArg::Text(&outsider)],
                )
                .await,
                "active member",
            );
            db.sql(&format!(
                "update public.profiles set active=false where id='{b}'"
            ))
            .await?;
            assert_err_matches(
                call_value(
                    &db,
                    &a,
                    "transfer_topic_group_owner",
                    &[SqlArg::Text(&group), SqlArg::Text(&b)],
                )
                .await,
                "active member",
            );
            db.sql(&format!(
                "update public.profiles set active=true where id='{b}'"
            ))
            .await?;
            call_value(
                &db,
                &a,
                "transfer_topic_group_owner",
                &[SqlArg::Text(&group), SqlArg::Text(&b)],
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select owner_id from public.chat_rooms where id='{group}'"
                ))
                .await?,
                b
            );
            assert_err_matches(
                call_value(&db, &b, "leave_topic_group", &[SqlArg::Text(&group)]).await,
                "Transfer ownership",
            );
            checks += 1;
            println!("PASS Only owner can transfer to a current active member; owner cannot leave");

            // Case 2: Previous owner can leave and loses room, messages and settings
            call_value(&db, &a, "leave_topic_group", &[SqlArg::Text(&group)]).await?;
            assert_eq!(
                db.sql(&format!(
                    "select removed_at is not null from public.chat_members where room_id='{group}' and user_id='{a}'"
                ))
                .await?,
                "t"
            );
            assert_err_matches(
                call_value(&db, &a, "chat_group_settings", &[SqlArg::Text(&group)]).await,
                "denied",
            );
            assert_err_matches(
                call_value(
                    &db,
                    &a,
                    "chat_messages",
                    &[
                        SqlArg::Text(&group),
                        SqlArg::Null,
                        SqlArg::Null,
                        SqlArg::Text(""),
                        SqlArg::Text("40"),
                    ],
                )
                .await,
                "denied",
            );
            assert_err_matches(
                call_value(&db, &a, "leave_topic_group", &[SqlArg::Text(&group)]).await,
                "denied",
            );
            checks += 1;
            println!("PASS Previous owner can leave and loses room, messages and settings");

            // Case 3: Concurrent target departure and transfer cannot leave a nonmember owner
            let second = db
                .actor(
                    &b,
                    &format!(
                        "select public.create_chat_group('Parallel',array['{c}'::uuid],'topic',null)"
                    ),
                )
                .await?;
            let transfer_args = [SqlArg::Text(&second), SqlArg::Text(&c)];
            let leave_args = [SqlArg::Text(&second)];
            let (r_transfer, r_leave) = tokio::join!(
                call_value(&db, &b, "transfer_topic_group_owner", &transfer_args),
                call_value(&db, &c, "leave_topic_group", &leave_args),
            );
            let outcomes = [r_transfer, r_leave];
            assert_eq!(outcomes.iter().filter(|x| x.is_ok()).count(), 1);
            assert_eq!(outcomes.iter().filter(|x| x.is_err()).count(), 1);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_rooms r join public.chat_members m on m.room_id=r.id and m.user_id=r.owner_id and m.removed_at is null where r.id='{second}'"
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Concurrent target departure and transfer cannot leave a nonmember owner");

            // Case 4: Direct and general rooms reject voluntary departure or transfer
            let dm = call_value(&db, &b, "create_dm", &[SqlArg::Text(&c)]).await?;
            assert_err_matches(
                call_value(&db, &b, "leave_topic_group", &[SqlArg::Text(&dm)]).await,
                "denied",
            );
            assert_err_matches(
                call_value(
                    &db,
                    &b,
                    "transfer_topic_group_owner",
                    &[SqlArg::Text(&dm), SqlArg::Text(&c)],
                )
                .await,
                "denied",
            );
            assert_err_matches(
                db.sql(&format!(
                    "set role anon;select public.leave_topic_group('{group}')"
                ))
                .await,
                "permission denied",
            );
            checks += 1;
            println!("PASS Direct and general rooms reject voluntary departure or transfer");

            println!("{checks} group ownership SQL checks passed");
            Ok(())
        },
    )
    .await
    .expect("db_chat_group_ownership failed");
}
