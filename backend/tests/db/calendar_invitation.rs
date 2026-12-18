//! Ported from `scripts/calendar-invitation-db-tests.mjs`.
//! Verifies publication-version, recipient, revision and inbox boundaries on migrated PostgreSQL.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(code),
        "expected error matching '{code}', got {err}"
    );
}

async fn call_jsonb(db: &TestDatabase, id: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(id, &format!("select to_jsonb(public.{expression})"))
        .await
}

#[tokio::test]
async fn db_calendar_invitation() {
    if !qa::require_portal_test_mode("db_calendar_invitation") {
        return;
    }

    with_default_test_database("calendar_invitation", |db| async move {
        let admin = random_uuid();
        let lecturer = random_uuid();
        let other = random_uuid();
        let participant = random_uuid();
        let event = random_uuid();

        let users_values = [&admin, &lecturer, &other, &participant]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values
        {users_values};
      insert into public.user_roles(user_id,role)
        values ({},'admin'),({},'lecturer'),({},'client'),({},'participant');
      update public.profiles set display_name = 'Fictional %_ calendar instructor' where id = {};
      insert into public.global_events(id,title,starts_at,ends_at,published)
        values ({},'Fictional invited session','2060-04-01T08:00:00Z','2060-04-01T09:00:00Z',true);",
            q(&admin),
            q(&lecturer),
            q(&other),
            q(&participant),
            q(&lecturer),
            q(&event),
        ))
        .await?;

        let code = |id: &str| {
            let db = db.clone();
            let stmt = format!("select luminovia_user_id from public.profiles where id = {}", q(id));
            async move { db.sql(&stmt).await }
        };
        let recipient = code(&lecturer).await?;
        let excluded = code(&participant).await?;

        let list = |id: &str, version: Option<i64>| {
            let db = db.clone();
            let id = id.to_owned();
            let expr = match version {
                Some(v) => format!("calendar_invitations({},{v})", q(&event)),
                None => "calendar_invitations()".to_owned(),
            };
            async move { call_jsonb(&db, &id, &expr).await }
        };
        let search = |id: &str, value: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let expr = format!(
                "calendar_invitation_recipients({},1,{})",
                q(&event),
                q(value),
            );
            async move { call_jsonb(&db, &id, &expr).await }
        };
        let exact = |id: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let expr = format!("calendar_invitations(p_event_id => {})", q(&event));
            async move { call_jsonb(&db, &id, &expr).await }
        };
        let set = |id: &str, version: i64, user_code: &str, invited: bool, revision: i64| {
            let db = db.clone();
            let id = id.to_owned();
            let expr = format!(
                "set_calendar_invitation({},{version},{},{invited},{revision})",
                q(&event),
                q(user_code),
            );
            async move { call_jsonb(&db, &id, &expr).await }
        };
        let reply = |id: &str, version: i64, revision: i64, response: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let expr = format!(
                "reply_calendar_invitation({},{version},{revision},{})",
                q(&event),
                q(response),
            );
            async move { call_jsonb(&db, &id, &expr).await }
        };
        let notifications = |id: &str| {
            let db = db.clone();
            let id = id.to_owned();
            async move {
                let inbox = call_jsonb(&db, &id, "notification_inbox()").await?;
                let filtered: Vec<Value> = inbox["items"]
                    .as_array()
                    .expect("inbox items")
                    .iter()
                    .filter(|item| item["kind"] == "calendar_invitation")
                    .cloned()
                    .collect();
                Ok::<Vec<Value>, QaError>(filtered)
            }
        };

        assert_rejects_code(set(&lecturer, 1, &recipient, true, 0).await, "42501");
        assert_rejects_code(list(&other, Some(1)).await, "42501");
        assert_rejects_code(search(&other, "%_").await, "42501");
        assert_eq!(search(&admin, "%X_").await?, json!([]));
        assert_eq!(
            search(&admin, "%_").await?,
            json!([
                {
                    "user_code": recipient,
                    "name": "Fictional %_ calendar instructor",
                    "revision": 0,
                }
            ])
        );
        assert_rejects_code(set(&admin, 1, &excluded, true, 0).await, "22023");
        assert_eq!(
            set(&admin, 1, &recipient.to_lowercase(), true, 0).await?,
            true
        );
        assert_eq!(set(&admin, 1, &recipient, true, 0).await?, true);
        assert_eq!(list(&lecturer, None).await?["items"][0]["response"], "pending");
        assert_eq!(
            list(&other, None).await?,
            json!({ "items": [], "next_cursor": null })
        );
        assert_eq!(
            notifications(&lecturer).await?[0]["href"],
            format!("/calendar?invitation={event}#calendar-invitations")
        );
        assert_eq!(exact(&lecturer).await?, list(&lecturer, None).await?);
        assert_eq!(
            exact(&other).await?,
            json!({ "items": [], "next_cursor": null })
        );
        assert_eq!(search(&admin, "%_").await?, json!([]));
        assert_eq!(notifications(&other).await?, Vec::<Value>::new());

        assert_rejects_code(reply(&other, 1, 1, "accepted").await, "42501");
        assert_eq!(reply(&lecturer, 1, 1, "tentative").await?, true);
        assert_eq!(reply(&lecturer, 1, 1, "tentative").await?, true);
        assert_rejects_code(reply(&lecturer, 1, 1, "declined").await, "40001");
        assert_eq!(list(&admin, Some(1)).await?[0]["response"], "tentative");
        assert!(
            notifications(&lecturer).await?[0]["read_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "expected read_at to be set"
        );

        assert_eq!(set(&admin, 1, &recipient, false, 2).await?, true);
        assert_eq!(
            list(&lecturer, None).await?,
            json!({ "items": [], "next_cursor": null })
        );
        assert_eq!(notifications(&lecturer).await?, Vec::<Value>::new());
        assert_eq!(
            exact(&lecturer).await?,
            json!({ "items": [], "next_cursor": null })
        );
        assert_eq!(search(&admin, "%_").await?[0]["revision"], 3);
        assert_rejects_code(reply(&lecturer, 1, 3, "accepted").await, "42501");
        assert_eq!(set(&admin, 1, &recipient, true, 3).await?, true);
        assert_eq!(list(&lecturer, None).await?["items"][0]["response"], "pending");
        assert_eq!(reply(&lecturer, 1, 4, "accepted").await?, true);

        db.sql(&format!(
            "update public.global_events set version = 2 where id = {}",
            q(&event),
        ))
        .await?;
        assert_rejects_code(set(&admin, 1, &recipient, true, 5).await, "40001");
        assert_eq!(
            list(&lecturer, None).await?,
            json!({ "items": [], "next_cursor": null })
        );
        assert_eq!(notifications(&lecturer).await?, Vec::<Value>::new());
        assert_eq!(list(&admin, Some(2)).await?, json!([]));
        assert_eq!(set(&admin, 2, &recipient, true, 0).await?, true);

        db.sql(&format!(
            "update public.global_events set published = false where id = {}",
            q(&event),
        ))
        .await?;
        assert_rejects_code(reply(&lecturer, 2, 1, "accepted").await, "42501");
        assert_eq!(notifications(&lecturer).await?, Vec::<Value>::new());

        db.sql(&format!(
            "with inserted as (
      insert into public.global_events(title, starts_at, ends_at, published)
      select 'Fictional paged invitation', '2061-04-01T08:00:00Z'::timestamptz,
        '2061-04-01T09:00:00Z'::timestamptz, true from generate_series(1, 51)
      returning id, version
    )
    insert into private.global_event_invitations(event_id,event_version,recipient_id)
    select id,version,{} from inserted",
            q(&lecturer),
        ))
        .await?;
        let first = list(&lecturer, None).await?;
        let first_items = first["items"].as_array().expect("first items");
        assert_eq!(first_items.len(), 50);
        let next_at = first["next_cursor"]["at"]
            .as_str()
            .expect("next_cursor.at");
        let next_id = first["next_cursor"]["id"]
            .as_str()
            .expect("next_cursor.id");
        let next = call_jsonb(
            &db,
            &lecturer,
            &format!(
                "calendar_invitations(\n      p_after_at => {}, p_after_id => {})",
                q(next_at),
                q(next_id),
            ),
        )
        .await?;
        let next_items = next["items"].as_array().expect("next items");
        assert_eq!(next_items.len(), 1);
        assert_eq!(next["next_cursor"], Value::Null);
        assert!(
            !first_items
                .iter()
                .any(|row| row["event_id"] == next_items[0]["event_id"])
        );
        println!(
            "PASS Calendar invitations and replies stay bound to the current published version and recipient."
        );
        Ok(())
    })
    .await
    .expect("db_calendar_invitation failed");
}
