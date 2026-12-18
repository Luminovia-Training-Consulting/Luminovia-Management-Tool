//! Ported from `scripts/chat-topic-message-pins-db-tests.mjs`.
//! Real isolated PostgreSQL/RLS checks for topic-group message pins and deletion scopes.

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_42501<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected 42501");
    assert!(err.matches("42501"), "expected 42501, got {err}");
}

async fn call(db: &TestDatabase, who: &str, statement: &str, aal: &str) -> Result<String, QaError> {
    db.actor_with_aal(who, aal, statement).await
}

async fn pins(
    db: &TestDatabase,
    portal: &ContractValidator,
    who: &str,
    room: &str,
    aal: &str,
) -> Result<Vec<Value>, QaError> {
    let raw = call(
        db,
        who,
        &format!("select public.chat_topic_pinned_messages({})", q(room)),
        aal,
    )
    .await?;
    let val: Value = serde_json::from_str(&raw)?;
    portal.validate_rpc_response("chat_topic_pinned_messages", 200, &val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected JSON array from chat_topic_pinned_messages"))
}

async fn change_pin(
    db: &TestDatabase,
    who: &str,
    message: &str,
    pin: bool,
    aal: &str,
) -> Result<String, QaError> {
    call(
        db,
        who,
        &format!(
            "select public.set_chat_topic_message_pin({},{pin})",
            q(message)
        ),
        aal,
    )
    .await
}

#[tokio::test]
async fn db_chat_topic_message_pins() {
    if !qa::require_portal_test_mode("db_chat_topic_message_pins") {
        return;
    }

    with_default_test_database("topic_message_pins", |db| async move {
        let owner = random_uuid();
        let member = random_uuid();
        let admin = random_uuid();
        let foreign = random_uuid();

        let users_sql = [&owner, &member, &admin, &foreign]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)\n\
             values {users_sql};\n\
             insert into public.user_roles(user_id,role) values ({},'lecturer'),({},'lecturer'),({},'admin'),({},'admin');\n\
             update public.profiles set display_name='Fictional person';",
            q(&owner),
            q(&member),
            q(&admin),
            q(&foreign),
        ))
        .await?;

        let room = call(
            &db,
            &owner,
            &format!(
                "select public.create_chat_group('Fictional topic',array[{},{}]::uuid[])",
                q(&member),
                q(&admin),
            ),
            "aal1",
        )
        .await?;
        let msg = call(
            &db,
            &member,
            &format!(
                "select public.send_message({},'Fictional pinned message',{})",
                q(&room),
                q(&random_uuid()),
            ),
            "aal1",
        )
        .await?;

        let portal = ContractValidator::portal();

        assert_42501(change_pin(&db, &member, &msg, true, "aal1").await);
        assert_42501(change_pin(&db, &foreign, &msg, true, "aal2").await);
        change_pin(&db, &admin, &msg, true, "aal1").await?;
        let (pin_first, pin_second) = tokio::join!(
            change_pin(&db, &owner, &msg, true, "aal1"),
            change_pin(&db, &owner, &msg, true, "aal1"),
        );
        pin_first?;
        pin_second?;

        assert_eq!(pins(&db, portal, &member, &room, "aal1").await?.len(), 1);
        assert_eq!(
            pins(&db, portal, &member, &room, "aal1").await?[0]["body"],
            "Fictional pinned message"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where resource_id={} and action='chat.message_pinned'",
                q(&msg),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select content_version from public.messages where id={}",
                q(&msg),
            ))
            .await?,
            "1"
        );
        let message_scope = db
            .sql_json(&format!(
                "select private.deletion_snapshot('message',{})",
                q(&msg),
            ))
            .await?;
        assert_eq!(
            message_scope["counts"]["private.chat_topic_message_pins"],
            1
        );
        println!(
            "PASS owner, permission-based moderator and current membership determine group pins; retry and deletion scope are exact"
        );

        change_pin(&db, &admin, &msg, false, "aal2").await?;
        assert_eq!(pins(&db, portal, &member, &room, "aal1").await?.len(), 0);
        change_pin(&db, &admin, &msg, true, "aal2").await?;
        call(
            &db,
            &member,
            &format!("select public.hide_chat_message({})", q(&msg)),
            "aal1",
        )
        .await?;
        assert_eq!(
            pins(&db, portal, &member, &room, "aal1").await?,
            Vec::<Value>::new()
        );
        assert_eq!(pins(&db, portal, &owner, &room, "aal1").await?.len(), 1);
        call(
            &db,
            &owner,
            &format!(
                "select public.manage_chat_member({},{},true)",
                q(&room),
                q(&member),
            ),
            "aal1",
        )
        .await?;
        assert_42501(pins(&db, portal, &member, &room, "aal1").await);
        assert_42501(change_pin(&db, &member, &msg, false, "aal1").await);
        assert_eq!(pins(&db, portal, &owner, &room, "aal1").await?.len(), 1);
        println!(
            "PASS personal hiding and membership revocation never expose other participants' pinned text"
        );

        call(
            &db,
            &admin,
            &format!("select public.delete_message({})", q(&msg)),
            "aal2",
        )
        .await?;
        assert_eq!(
            pins(&db, portal, &owner, &room, "aal1").await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.chat_topic_message_pins where message_id={}",
                q(&msg),
            ))
            .await?,
            "0"
        );
        assert_42501(change_pin(&db, &owner, &msg, true, "aal1").await);

        let competing = call(
            &db,
            &owner,
            &format!(
                "select public.send_message({},'Concurrent pin and delete',{})",
                q(&room),
                q(&random_uuid()),
            ),
            "aal1",
        )
        .await?;
        let delete_sql = format!("select public.delete_message({})", q(&competing));
        let (pin_outcome, delete_outcome) = tokio::join!(
            change_pin(&db, &owner, &competing, true, "aal1"),
            call(&db, &owner, &delete_sql, "aal1"),
        );
        delete_outcome?;
        if let Err(err) = pin_outcome {
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.chat_topic_message_pins where message_id={}",
                q(&competing),
            ))
            .await?,
            "0"
        );
        assert_eq!(
            pins(&db, portal, &owner, &room, "aal1").await?,
            Vec::<Value>::new()
        );

        let dm = call(
            &db,
            &owner,
            &format!("select public.create_dm({})", q(&admin)),
            "aal1",
        )
        .await?;
        let direct = call(
            &db,
            &owner,
            &format!(
                "select public.send_message({},'private dm',{})",
                q(&dm),
                q(&random_uuid()),
            ),
            "aal1",
        )
        .await?;
        assert_42501(change_pin(&db, &owner, &direct, true, "aal1").await);

        let err = db
            .sql(&format!(
                "begin;set local role anon;select public.chat_topic_pinned_messages({});commit",
                q(&room),
            ))
            .await
            .expect_err("expected 42501 or permission denied");
        assert!(
            err.matches("42501") || err.matches("permission denied"),
            "expected 42501|permission denied, got {err}"
        );
        println!("PASS deletion removes stale pins; DMs and anonymous access remain denied");
        Ok(())
    })
    .await
    .expect("db_chat_topic_message_pins failed");
}
