//! Ported from `scripts/chat-topic-invitations-db-tests.mjs`.
//! Verifies topic invitation consent, authority, isolation, retry binding,
//! serialized decisions, and reviewed deletion scope.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};

async fn call_rpc(
    db: &Arc<TestDatabase>,
    who: &str,
    fn_name: &str,
    args: &str,
) -> Result<String, qa::QaError> {
    db.actor(who, &format!("select public.{fn_name}({args})"))
        .await
}

async fn list_inbox(db: &Arc<TestDatabase>, who: &str) -> Result<Vec<Value>, qa::QaError> {
    let val = db
        .actor_json(
            who,
            "select coalesce(json_agg(x),'[]') from public.topic_invitation_inbox() x",
        )
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| qa::QaError::new("expected JSON array from topic_invitation_inbox"))
}

fn assert_err_code(res: Result<String, qa::QaError>, expected_code: &str, label: &str) {
    let err = res.expect_err(label);
    assert!(
        err.matches(expected_code),
        "{label}: expected {expected_code}, got {err}"
    );
}

#[tokio::test]
async fn db_chat_topic_invitations() {
    if !qa::require_portal_test_mode("db_chat_topic_invitations") {
        return;
    }

    with_default_test_database("chat_topic_invitations", |db| async move {
        let owner = qa::util::random_uuid();
        let peer = qa::util::random_uuid();
        let other = qa::util::random_uuid();
        let outsider = qa::util::random_uuid();

        let users_values = [&owner, &peer, &other, &outsider]
            .into_iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{})", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_values}; \
             insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'lecturer'),({},'participant');",
            q(&owner),
            q(&peer),
            q(&other),
            q(&outsider),
        ))
        .await?;

        let room = call_rpc(
            &db,
            &owner,
            "create_chat_group",
            &format!("{},array[{}]::uuid[],'topic',null", q("Fictional topic"), q(&other)),
        )
        .await?;

        let invite_peer = || {
            let db = &db;
            let owner = &owner;
            let args = format!("{},{}", q(&room), q(&peer));
            async move { call_rpc(db, owner, "invite_topic_member", &args).await }
        };

        assert_err_code(
            call_rpc(
                &db,
                &other,
                "invite_topic_member",
                &format!("{},{}", q(&room), q(&peer)),
            )
            .await,
            "42501",
            "non-owner invite rejected",
        );
        assert_err_code(
            call_rpc(
                &db,
                &owner,
                "invite_topic_member",
                &format!("{},{}", q(&room), q(&outsider)),
            )
            .await,
            "42501",
            "outsider invite rejected",
        );

        let id = invite_peer().await?;
        assert_eq!(invite_peer().await?, id);

        let peer_inbox = list_inbox(&db, &peer).await?;
        assert_eq!(peer_inbox[0]["id"], json!(id));
        assert_eq!(list_inbox(&db, &other).await?.len(), 0);
        assert_eq!(
            db.actor(
                &peer,
                &format!("select count(*) from public.chat_rooms where id={}", q(&room)),
            )
            .await?,
            "0"
        );

        assert_err_code(
            call_rpc(
                &db,
                &other,
                "respond_topic_invitation",
                &format!("{},true", q(&id)),
            )
            .await,
            "42501",
            "other responding to peer invitation rejected",
        );
        assert_err_code(
            db.actor(&peer, "select * from private.chat_topic_invitations")
                .await,
            "42501",
            "direct read of private.chat_topic_invitations rejected",
        );

        assert_eq!(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},true", q(&id)),
            )
            .await?,
            room
        );
        assert_eq!(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},true", q(&id)),
            )
            .await?,
            room
        );
        assert_eq!(
            db.actor(
                &peer,
                &format!("select count(*) from public.chat_rooms where id={}", q(&room)),
            )
            .await?,
            "1"
        );

        assert_err_code(
            call_rpc(&db, &owner, "revoke_topic_invitation", &q(&id)).await,
            "40001",
            "revoke accepted invitation rejected",
        );

        call_rpc(
            &db,
            &owner,
            "manage_chat_member",
            &format!("{},{},true", q(&room), q(&peer)),
        )
        .await?;
        assert_err_code(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},true", q(&id)),
            )
            .await,
            "42501",
            "re-accept after removal rejected",
        );

        let second = invite_peer().await?;
        assert_ne!(second, id);
        assert_eq!(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},false", q(&second)),
            )
            .await?,
            room
        );
        assert_eq!(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},false", q(&second)),
            )
            .await?,
            room
        );
        assert_err_code(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},true", q(&second)),
            )
            .await,
            "42501",
            "accept after decline rejected",
        );

        let third = invite_peer().await?;
        assert_ne!(third, second);
        let accept_args = format!("{},true", q(&third));
        let decline_args = format!("{},false", q(&third));
        let (r_accept, r_decline) = tokio::join!(
            call_rpc(&db, &peer, "respond_topic_invitation", &accept_args),
            call_rpc(&db, &peer, "respond_topic_invitation", &decline_args),
        );
        let fulfilled = [r_accept, r_decline].into_iter().filter(Result::is_ok).count();
        assert_eq!(fulfilled, 1);

        let transferred = call_rpc(
            &db,
            &owner,
            "create_chat_group",
            &format!(
                "{},array[{}]::uuid[],'topic',null",
                q("Fictional transfer"),
                q(&other)
            ),
        )
        .await?;
        let stale = call_rpc(
            &db,
            &owner,
            "invite_topic_member",
            &format!("{},{}", q(&transferred), q(&peer)),
        )
        .await?;
        call_rpc(
            &db,
            &owner,
            "transfer_topic_group_owner",
            &format!("{},{}", q(&transferred), q(&other)),
        )
        .await?;

        assert_err_code(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},true", q(&stale)),
            )
            .await,
            "42501",
            "stale owner invitation rejected after transfer",
        );
        assert!(
            !list_inbox(&db, &peer)
                .await?
                .iter()
                .any(|item| item["id"].as_str() == Some(stale.as_str()))
        );

        let fresh = call_rpc(
            &db,
            &other,
            "invite_topic_member",
            &format!("{},{}", q(&transferred), q(&peer)),
        )
        .await?;
        assert_ne!(fresh, stale);

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&peer)
        ))
        .await?;
        assert_eq!(
            db.actor(
                &other,
                &format!(
                    "select count(*) from public.topic_invitation_sent({})",
                    q(&transferred)
                ),
            )
            .await?,
            "0"
        );
        assert_err_code(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},true", q(&fresh)),
            )
            .await,
            "42501",
            "inactive peer response rejected",
        );
        assert!(list_inbox(&db, &peer).await?.is_empty());

        db.sql(&format!(
            "update public.profiles set active=true where id={}",
            q(&peer)
        ))
        .await?;
        assert_eq!(
            call_rpc(
                &db,
                &peer,
                "respond_topic_invitation",
                &format!("{},true", q(&fresh)),
            )
            .await?,
            transferred
        );

        let scope = db
            .sql_json(&format!(
                "select private.deletion_snapshot('chat_room',{})",
                q(&room)
            ))
            .await?;
        assert_eq!(scope["counts"]["private.chat_topic_invitations"], 1);
        let account_scope = db
            .sql_json(&format!(
                "select private.deletion_snapshot('account',{})",
                q(&peer)
            ))
            .await?;
        assert_eq!(account_scope["counts"]["private.chat_topic_invitations"], 2);

        let anon_err = db
            .actor(
                &peer,
                "set local role anon;select public.topic_invitation_inbox()",
            )
            .await
            .expect_err("expected anon denial");
        assert!(
            anon_err.matches("42501") || anon_err.matches("permission denied"),
            "expected 42501 or permission denied, got {anon_err}"
        );

        println!(
            "PASS topic invitations require owner and invitee consent, preserve isolation, bind retries, serialize decisions and enter reviewed deletion scope"
        );
        Ok(())
    })
    .await
    .expect("db_chat_topic_invitations failed");
}
