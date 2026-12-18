//! Ported from `scripts/retire-owner-role-db-tests.mjs`.
//! Replays the real role upgrade with legacy accounts and immutable audience records.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{random_uuid, read_migration_text};

const MIGRATION: &str = "20261210100100_retire_owner_account_role.sql";

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(code),
        "expected error matching '{code}', got {err}"
    );
}

#[tokio::test]
async fn db_retire_owner_role() {
    if !qa::require_portal_test_mode("db_retire_owner_role") {
        return;
    }

    with_test_database(
        "retire_owner",
        TestDatabaseOptions::migrations_through("20261210100099"),
        |db| async move {
            let legacy = random_uuid();
            let dual = random_uuid();
            let admin = random_uuid();
            let manager = random_uuid();
            let invitation = random_uuid();

            let users_values = [&legacy, &dual, &admin, &manager]
                .iter()
                .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "
      insert into auth.users(id,email) values
        {users_values};
      insert into public.user_roles(user_id,role) values
        ({},'owner'),({},'lecturer'),
        ({},'owner'),({},'admin'),({},'admin'),({},'management');
      insert into public.invitation_requests(id,actor_id,idempotency_key,email,requested_role)
      values ({},{},{},'fictional-retired-role@example.invalid','owner');
    ",
                q(&legacy),
                q(&legacy),
                q(&dual),
                q(&dual),
                q(&admin),
                q(&manager),
                q(&invitation),
                q(&legacy),
                q(&random_uuid()),
            ))
            .await?;

            let who = |id: &str| {
                let db = db.clone();
                let id = id.to_owned();
                async move { db.actor_json(&id, "select public.account_me()").await }
            };

            let old = who(&legacy).await?;
            let now = now_ms();
            let old_audience = json!({
                "title_de": "Fiktive interne Mitteilung",
                "title_en": "Fictional internal announcement",
                "body_de": "Historischer interner Hinweis.",
                "body_en": "Historical internal notice.",
                "important": false,
                "audience_roles": ["owner"],
                "starts_at": format_utc_millis(now - 60_000)?,
                "ends_at": format_utc_millis(now + 86_400_000)?,
                "time_zone": "Europe/Berlin",
            });

            let announcement = |id: Option<&str>, action: &str, version: i64, body: Value| {
                let db = db.clone();
                let legacy = legacy.clone();
                let id_sql = match id {
                    Some(val) => q(val),
                    None => "null".to_owned(),
                };
                let stmt = format!(
                    "select public.manage_announcement({id_sql},{},{version},{},{}::jsonb)",
                    q(action),
                    q(&random_uuid()),
                    q(&body.to_string()),
                );
                async move { db.actor_json(&legacy, &stmt).await }
            };

            let draft = announcement(None, "save", 0, old_audience.clone()).await?;
            let draft_id = draft["id"].as_str().expect("draft id").to_owned();
            let draft_ver = draft["version"].as_i64().expect("draft version");
            let publication = announcement(Some(&draft_id), "publish", draft_ver, json!({})).await?;
            let unpublished = announcement(None, "save", 0, old_audience.clone()).await?;

            let visible = |id: &str| {
                let db = db.clone();
                let id = id.to_owned();
                async move { db.actor_json(&id, "select public.announcements()").await }
            };
            assert_eq!(
                visible(&legacy).await?["items"]
                    .as_array()
                    .expect("legacy items")
                    .len(),
                1
            );
            assert_eq!(
                visible(&admin).await?["items"]
                    .as_array()
                    .expect("admin items")
                    .len(),
                0
            );

            // A legacy account may need to recover a missing device. Its existing
            // grant is equivalent; a new account must still pass the pairing check.
            db.sql("update private.privileged_authenticator_policy set mode='required'")
                .await?;
            db.sql(read_migration_text(MIGRATION)?).await?;
            assert_rejects_code(
                db.sql(&format!(
                    "insert into public.user_roles(user_id,role) values ({},'admin')",
                    q(&manager),
                ))
                .await,
                "55000",
            );
            db.sql("update private.privileged_authenticator_policy set mode='disabled'")
                .await?;

            let migrated = who(&legacy).await?;
            assert_eq!(migrated["profile"]["id"], old["profile"]["id"]);
            assert_eq!(migrated["roles"], json!(["admin", "lecturer"]));
            assert_eq!(migrated["permissions"], old["permissions"]);
            assert_eq!(who(&dual).await?["roles"], json!(["admin"]));
            assert_eq!(who(&manager).await?["roles"], json!(["management"]));
            assert_eq!(
                db.sql("select count(*) from public.role_permissions where role='owner'")
                    .await?,
                "0"
            );
            assert_rejects_code(
                db.sql(&format!(
                    "insert into public.user_roles(user_id,role) values ({},'owner')",
                    q(&legacy),
                ))
                .await,
                "23514",
            );
            println!(
                "PASS Legacy administrators retain identity and permissions, including existing authenticator policy"
            );

            assert_eq!(
                db.sql_json(&format!(
                    "select jsonb_build_array(requested_role,status,superseded_at is not null)\n        from public.invitation_requests where id={}",
                    q(&invitation),
                ))
                .await?,
                json!(["owner", "failed", true])
            );
            let replacement = db
                .actor_json(
                    &legacy,
                    &format!(
                        "select public.reserve_account_invitation('fictional-retired-role@example.invalid','Fictional administrator','admin',null,{})",
                        q(&random_uuid()),
                    ),
                )
                .await?;
            assert_eq!(replacement["status"], "reserved");
            let published_id = publication["published"]["id"]
                .as_str()
                .expect("published id");
            assert_eq!(
                db.sql(&format!(
                    "select audience_roles from private.announcement_revisions where id={}",
                    q(published_id),
                ))
                .await?,
                "{owner}"
            );
            assert_eq!(
                visible(&admin).await?["items"]
                    .as_array()
                    .expect("admin items")
                    .len(),
                0
            );
            assert_rejects_code(
                announcement(None, "save", 0, old_audience).await,
                "22023",
            );
            let unpublished_id = unpublished["id"].as_str().expect("unpublished id");
            let unpublished_ver = unpublished["version"].as_i64().expect("unpublished version");
            assert_rejects_code(
                announcement(Some(unpublished_id), "publish", unpublished_ver, json!({})).await,
                "22023",
            );
            println!(
                "PASS Legacy invitations cannot grant Admin and immutable announcements gain no audience"
            );

            let role_edit = |who_id: &str, target: &str, role: &str| {
                let db = db.clone();
                let who_id = who_id.to_owned();
                let stmt = format!(
                    "select public.set_account_roles({},array[{}]::text[])",
                    q(target),
                    q(role),
                );
                async move { db.actor(&who_id, &stmt).await }
            };
            assert_rejects_code(role_edit(&manager, &legacy, "lecturer").await, "42501");
            assert_rejects_code(role_edit(&legacy, &manager, "owner").await, "22023");
            assert_rejects_code(
                db.actor(
                    &legacy,
                    &format!("select public.set_user_active({},false)", q(&admin)),
                )
                .await,
                "42501",
            );
            let peer = db
                .actor(
                    &legacy,
                    &format!(
                        "select item->'can_assign_roles', item->'can_change_active'\n       from jsonb_array_elements(public.account_users('',50,0)->'items') item\n       where item->>'id'={}",
                        q(&admin),
                    ),
                )
                .await?;
            assert_eq!(peer, "true|false");
            role_edit(&legacy, &dual, "management").await?;
            role_edit(&legacy, &admin, "management").await?;
            assert_rejects_code(role_edit(&legacy, &legacy, "lecturer").await, "22023");
            println!(
                "PASS Management stays subordinate and the last active administrator stays protected"
            );

            Ok(())
        },
    )
    .await
    .expect("db_retire_owner_role failed");
}
