//! Ported from `scripts/chat-personal-deletion-db-tests.mjs`.
//! Replay the migration and exercise the real RPCs as separate room members.

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn post_message(
    db: &TestDatabase,
    who: &str,
    room: &str,
    body: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.send_message({},{},{},null)",
            q(room),
            q(body),
            q(&random_uuid()),
        ),
    )
    .await
}

async fn clear_personal_chat(db: &TestDatabase, who: &str, room: &str) -> Result<String, QaError> {
    db.actor(
        who,
        &format!("select public.clear_personal_chat({})", q(room)),
    )
    .await
}

async fn room_summary(db: &TestDatabase, who: &str, room: &str) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "select row_to_json(r) from public.chat_rooms_with_manual_unread() r where id={}",
            q(room),
        ),
    )
    .await
}

async fn history_count(
    db: &TestDatabase,
    who: &str,
    room: &str,
    search: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select count(*) from public.chat_messages_with_mentions({},p_search=>{})",
            q(room),
            q(search),
        ),
    )
    .await
}

async fn search_count(db: &TestDatabase, who: &str, term: &str) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select jsonb_array_length(public.unified_search({},'chats')->'items')",
            q(term),
        ),
    )
    .await
}

#[tokio::test]
async fn db_chat_personal_deletion() {
    if !qa::require_portal_test_mode("db_chat_personal_deletion") {
        return;
    }

    with_default_test_database("chat_personal_deletion", |db| async move {
        let a = random_uuid();
        let b = random_uuid();
        let outsider = random_uuid();
        let course = random_uuid();

        for user in [&a, &b, &outsider] {
            let email = format!("{user}@example.invalid");
            db.sql(&format!(
                "insert into auth.users(id,email) values ({},{});\n          insert into public.user_roles(user_id,role) values ({},'lecturer');",
                q(user),
                q(&email),
                q(user),
            ))
            .await?;
        }

        let dm = db
            .actor(&a, &format!("select public.create_dm({})", q(&b)))
            .await?;
        db.sql(&format!(
            "insert into public.chat_rooms(id,kind,title) values ({},'lecturer_course','Fictional course');\n      insert into public.chat_members(room_id,user_id) values ({},{}),({},{});",
            q(&course),
            q(&course),
            q(&a),
            q(&course),
            q(&b),
        ))
        .await?;

        assert_rejected(clear_personal_chat(&db, &outsider, &dm).await, "42501");
        assert_rejected(
            db.sql(&format!(
                "set role anon; select public.clear_personal_chat({})",
                q(&dm),
            ))
            .await,
            "42501",
        );

        clear_personal_chat(&db, &a, &dm).await?;
        assert_eq!(room_summary(&db, &a, &dm).await?["personal_deleted"], true);
        assert_eq!(room_summary(&db, &b, &dm).await?["personal_deleted"], false);

        post_message(&db, &b, &dm, "Fictional previous note").await?;
        post_message(&db, &a, &dm, "Fictional reply").await?;
        assert_eq!(room_summary(&db, &a, &dm).await?["personal_deleted"], false);

        db.actor(
            &a,
            &format!(
                "select public.set_chat_pin({},true);\n      select public.set_chat_personal_archive({},true);\n      select public.mark_chat_unread({});",
                q(&dm),
                q(&dm),
                q(&dm),
            ),
        )
        .await?;

        clear_personal_chat(&db, &a, &dm).await?;
        clear_personal_chat(&db, &a, &dm).await?;
        let removed = room_summary(&db, &a, &dm).await?;
        assert_eq!(removed["personal_deleted"], true);
        assert_eq!(removed["last_message_preview"], Value::Null);
        assert_eq!(removed["last_message_at"], Value::Null);
        assert_eq!(removed["unread_count"], 0);
        assert_eq!(removed["manual_unread"], false);
        assert_eq!(
            db.actor(&a, "select cardinality(public.chat_pinned_rooms())")
                .await?,
            "0"
        );
        assert_eq!(
            db.actor(&a, "select cardinality(public.chat_personal_archives())")
                .await?,
            "0"
        );
        assert_eq!(history_count(&db, &a, &dm, "").await?, "0");
        assert_eq!(history_count(&db, &a, &dm, "Fictional").await?, "0");
        assert_eq!(search_count(&db, &a, "previous note").await?, "0");
        assert_eq!(
            db.actor(
                &a,
                &format!("select count(*) from public.messages where room_id={}", q(&dm)),
            )
            .await?,
            "0"
        );
        assert_eq!(history_count(&db, &b, &dm, "").await?, "2");
        assert_eq!(search_count(&db, &b, "previous note").await?, "1");
        assert_eq!(room_summary(&db, &b, &dm).await?["personal_deleted"], false);

        post_message(&db, &b, &dm, "Fictional   fresh   note").await?;
        let reopened = room_summary(&db, &a, &dm).await?;
        assert_eq!(reopened["personal_deleted"], false);
        assert_eq!(reopened["last_message_preview"], "Fictional fresh note");
        assert_eq!(reopened["unread_count"], 1);
        assert_eq!(history_count(&db, &a, &dm, "").await?, "1");
        assert_eq!(history_count(&db, &b, &dm, "").await?, "3");

        post_message(&db, &b, &course, "Fictional course note").await?;
        clear_personal_chat(&db, &a, &course).await?;
        assert_eq!(
            room_summary(&db, &a, &course).await?["personal_deleted"],
            true
        );
        assert_eq!(history_count(&db, &a, &course, "").await?, "0");
        assert_eq!(history_count(&db, &b, &course, "").await?, "1");
        assert_eq!(
            room_summary(&db, &b, &course).await?["personal_deleted"],
            false
        );

        db.sql(&format!(
            "update public.chat_members set removed_at=clock_timestamp()\n      where room_id={} and user_id={}",
            q(&course),
            q(&a),
        ))
        .await?;
        assert_rejected(clear_personal_chat(&db, &a, &course).await, "42501");

        println!(
            "PASS personal chat deletion, privacy, history, unread state, reopening and course membership"
        );
        Ok(())
    })
    .await
    .expect("db_chat_personal_deletion failed");
}
