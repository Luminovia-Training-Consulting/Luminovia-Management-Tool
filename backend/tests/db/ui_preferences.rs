//! Ported from `scripts/ui-preferences-db-tests.mjs`.
//! Current own-account UI settings, guest access and denied callers in a disposable replay.

use crate::qa::{
    self, QaError,
    contracts::assert_lms_response,
    db::{TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database},
    util::{random_uuid, read_migration_text},
};
use serde_json::{Value, json};
use std::sync::Arc;

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn read_lms_ui_preferences(db: &TestDatabase, id: &str) -> Result<Value, QaError> {
    let result = db.actor_json(id, "select public.ui_preferences()").await?;
    assert_lms_response("ui_preferences", &result)?;
    Ok(result)
}

async fn save_lms_ui_preferences(
    db: &TestDatabase,
    id: &str,
    patch: &Value,
) -> Result<Value, QaError> {
    let result = db
        .actor_json(
            id,
            &format!(
                "select public.save_ui_preferences({}::jsonb)",
                q(&patch.to_string())
            ),
        )
        .await?;
    assert_lms_response("save_ui_preferences", &result)?;
    Ok(result)
}

#[tokio::test]
async fn db_ui_preferences() {
    if !qa::require_portal_test_mode("db_ui_preferences") {
        return;
    }

    with_default_test_database("ui_preferences", |db: Arc<TestDatabase>| async move {
        let lecturer = random_uuid();
        let peer = random_uuid();
        let guest = random_uuid();
        let inactive = random_uuid();

        // Email delivery deliberately rejects unconfirmed Auth addresses.
        db.sql(&format!(
            "insert into auth.users(id, email, email_confirmed_at)
               values
    ({},'lecturer@example.invalid',now()),({},'peer@example.invalid',now()),
    ({},'guest@example.invalid',now()),({},'inactive@example.invalid',now());
    insert into public.user_roles(user_id,role) values
    ({},'lecturer'),({},'lecturer'),({},'guest'),({},'lecturer');
    update public.profiles set active=false where id={};",
            q(&lecturer),
            q(&peer),
            q(&guest),
            q(&inactive),
            q(&lecturer),
            q(&peer),
            q(&guest),
            q(&inactive),
            q(&inactive),
        ))
        .await?;

        assert_eq!(
            read_lms_ui_preferences(&db, &lecturer).await?,
            json!({
                "language": "en",
                "theme": "system",
                "sidebar_collapsed": false,
                "version": 0,
            })
        );

        let updated = db
            .actor_json(
                &lecturer,
                r#"select public.save_ui_preferences('{"language":"en","theme":"dark","sidebar_collapsed":true}'::jsonb)"#,
            )
            .await?;
        assert_lms_response("save_ui_preferences", &updated)?;
        assert_eq!(
            updated,
            json!({
                "language": "en",
                "theme": "dark",
                "sidebar_collapsed": true,
                "version": 1,
            })
        );
        assert_eq!(read_lms_ui_preferences(&db, &peer).await?["theme"], "system");
        assert_eq!(
            db.sql(&format!(
                "select locale from public.profiles where id={}",
                q(&lecturer)
            ))
            .await?,
            "en"
        );

        let patch = db
            .actor_json(
                &lecturer,
                r#"select public.save_ui_preferences('{"theme":"light"}'::jsonb)"#,
            )
            .await?;
        assert_eq!(patch["language"], "en");
        assert_eq!(patch["sidebar_collapsed"], true);
        assert_eq!(patch["version"], 2);

        let german = db
            .actor_json(
                &lecturer,
                r#"select public.save_ui_preferences('{"language":"de"}'::jsonb)"#,
            )
            .await?;
        assert_lms_response("save_ui_preferences", &german)?;
        assert_eq!(
            read_lms_ui_preferences(&db, &lecturer).await?,
            json!({
                "language": "de",
                "theme": "light",
                "sidebar_collapsed": true,
                "version": 3,
            })
        );

        let saved_profile = db
            .actor_json(
                &lecturer,
                r#"select public.save_account_profile('{"display_name":"Fictional lecturer"}'::jsonb)"#,
            )
            .await?;
        assert_eq!(saved_profile["profile"]["locale"], "de");
        assert_eq!(read_lms_ui_preferences(&db, &peer).await?["language"], "en");

        db.sql(&format!(
            "update private.delivery_preferences set email_enabled=true where user_id={};
        insert into public.notifications(user_id,kind,resource_id)
        values ({}, 'claim_cancelled', {});",
            q(&lecturer),
            q(&lecturer),
            q(&random_uuid()),
        ))
        .await?;

        let leased = db
            .sql("begin;set local role service_role;select public.lease_notification_emails(1)->0;commit;")
            .await?;
        assert!(
            !leased.is_empty(),
            "A confirmed, opted-in recipient should have a deliverable notice."
        );
        let lease: Value = serde_json::from_str(&leased)?;
        let lease_id = lease["id"]
            .as_str()
            .ok_or_else(|| QaError::new("lease missing id"))?;
        let lease_token = lease["lease_token"]
            .as_str()
            .ok_or_else(|| QaError::new("lease missing lease_token"))?;
        let delivery = db
            .sql_json(&format!(
                "begin;set local role service_role;
        select public.prepare_notification_email({},{});commit;",
                q(lease_id),
                q(lease_token),
            ))
            .await?;
        assert_eq!(delivery["locale"], "de");
        assert_eq!(read_lms_ui_preferences(&db, &guest).await?["language"], "en");

        db.actor(
            &guest,
            "set local request.path='/rpc/ui_preferences';select public.require_portal_access()",
        )
        .await?;
        assert_rejects_with(
            db.actor(
                &guest,
                "set local request.path='/rpc/finance_earnings';select public.require_portal_access()",
            )
            .await,
            "Operational portal access required",
        );

        let guest_saved = db
            .actor_json(
                &guest,
                r#"select public.save_ui_preferences('{"theme":"dark"}'::jsonb)"#,
            )
            .await?;
        assert_eq!(guest_saved["theme"], "dark");

        for payload in [
            "{}".to_owned(),
            format!(r#"{{"user_id":"{peer}"}}"#),
            r#"{"theme":"other"}"#.to_owned(),
            r#"{"language":"de-CH"}"#.to_owned(),
            r#"{"sidebar_collapsed":"yes"}"#.to_owned(),
        ] {
            assert_rejects_with(
                db.actor(
                    &lecturer,
                    &format!("select public.save_ui_preferences({}::jsonb)", q(&payload)),
                )
                .await,
                "Invalid UI preferences",
            );
        }

        assert_rejects_with(
            read_lms_ui_preferences(&db, &inactive).await,
            "Active account required",
        );
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.ui_preferences()','EXECUTE')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql(
                "select has_table_privilege('authenticated','private.account_ui_preferences','SELECT')"
            )
            .await?,
            "f"
        );

        println!(
            "PASS UI preferences: own state, partial updates, language locale, guest, validation and grants"
        );
        Ok(())
    })
    .await
    .expect("db_ui_preferences failed");
}

#[tokio::test]
async fn db_ui_preferences_upgrade() {
    if !qa::require_portal_test_mode("db_ui_preferences_upgrade") {
        return;
    }

    with_test_database(
        "ui_preferences_upgrade",
        TestDatabaseOptions::migrations_through("20261122010600"),
        |db: Arc<TestDatabase>| async move {
            let participant = random_uuid();
            let peer = random_uuid();
            let company = random_uuid();
            let link = random_uuid();

            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values
          ({},'participant@example.invalid',now()),({},'peer@example.invalid',now());
          insert into public.user_roles(user_id,role) values
          ({},'lecturer'),({},'lecturer')",
                q(&participant),
                q(&peer),
                q(&participant),
                q(&peer),
            ))
            .await?;

            let previous = save_lms_ui_preferences(
                &db,
                &participant,
                &json!({
                    "language": "en",
                    "theme": "dark",
                    "sidebar_collapsed": true,
                }),
            )
            .await?;
            let prev_version = previous["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("previous version must be integer"))?;

            db.sql(&format!(
                "update public.user_roles set role='participant' where user_id={};
          insert into public.organisations(id,name) values({},'Fictional preferences company');
          insert into private.company_participant_link_requests
            (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
            values({},{},{},{},'FICTIONAL',{},'accepted',now() + interval '1 day');
          insert into private.company_participant_memberships
            (organisation_id,user_id,status,link_request_id,invited_by,joined_at)
            values({},{},'active',{},{},now());",
                q(&participant),
                q(&company),
                q(&link),
                q(&company),
                q(&peer),
                q(&random_uuid()),
                q(&participant),
                q(&company),
                q(&participant),
                q(&link),
                q(&peer),
            ))
            .await?;

            assert_rejects_with(
                read_lms_ui_preferences(&db, &participant).await,
                "Active account required",
            );
            assert_rejects_with(
                save_lms_ui_preferences(&db, &participant, &json!({ "theme": "light" })).await,
                "Active account required",
            );

            db.sql(read_migration_text(
                "20261122010700_participant_ui_preferences.sql",
            )?)
            .await?;

            assert_eq!(read_lms_ui_preferences(&db, &participant).await?, previous);
            let mut expected_light = previous.clone();
            expected_light["theme"] = json!("light");
            expected_light["version"] = json!(prev_version + 1);
            assert_eq!(
                save_lms_ui_preferences(&db, &participant, &json!({ "theme": "light" })).await?,
                expected_light
            );

            assert_rejects_with(
                save_lms_ui_preferences(&db, &participant, &json!({ "user_id": peer })).await,
                "Invalid UI preferences",
            );
            assert_rejects_with(
                db.actor(&participant, "select * from private.account_ui_preferences")
                    .await,
                "permission denied",
            );

            for query in [
                "select public.get_welcome_progress()",
                "select public.save_welcome_progress('profile','active',0)",
                "select public.dashboard_preferences()",
            ] {
                assert_rejects_with(
                    db.actor(&participant, query).await,
                    "Active account required",
                );
            }

            db.sql(&format!(
                "update private.company_participant_memberships set status='removed',removed_at=now()
          where organisation_id={} and user_id={}",
                q(&company),
                q(&participant),
            ))
            .await?;
            assert_eq!(
                read_lms_ui_preferences(&db, &participant).await?["theme"],
                "light"
            );
            let mut expected_german = previous.clone();
            expected_german["language"] = json!("de");
            expected_german["theme"] = json!("light");
            expected_german["version"] = json!(prev_version + 2);
            assert_eq!(
                save_lms_ui_preferences(&db, &participant, &json!({ "language": "de" })).await?,
                expected_german
            );

            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&participant)
            ))
            .await?;
            assert_rejects_with(
                read_lms_ui_preferences(&db, &participant).await,
                "Active account required",
            );
            assert_rejects_with(
                save_lms_ui_preferences(&db, &participant, &json!({ "theme": "dark" })).await,
                "Active account required",
            );

            db.sql(&format!(
                "update public.profiles set active=true where id={};
          update auth.users set email_confirmed_at=null where id={}",
                q(&participant),
                q(&participant),
            ))
            .await?;
            assert_rejects_with(
                read_lms_ui_preferences(&db, &participant).await,
                "Active account required",
            );
            assert_rejects_with(
                save_lms_ui_preferences(&db, &participant, &json!({ "theme": "dark" })).await,
                "Active account required",
            );

            db.sql(&format!(
                "update auth.users set email_confirmed_at=now() where id={};
          delete from public.user_roles where user_id={} and role='participant'",
                q(&participant),
                q(&participant),
            ))
            .await?;
            assert_rejects_with(
                read_lms_ui_preferences(&db, &participant).await,
                "Active account required",
            );
            assert_rejects_with(
                save_lms_ui_preferences(&db, &participant, &json!({ "theme": "dark" })).await,
                "Active account required",
            );
            assert_eq!(read_lms_ui_preferences(&db, &peer).await?["version"], 0);

            println!(
                "PASS UI preferences upgrade preserves own state, remains personal after company removal, and rejects inactive, unconfirmed and removed account roles"
            );
            Ok(())
        },
    )
    .await
    .expect("db_ui_preferences_upgrade failed");
}

#[tokio::test]
async fn db_ui_preferences_locale_upgrade() {
    if !qa::require_portal_test_mode("db_ui_preferences_locale_upgrade") {
        return;
    }

    with_test_database(
        "ui_preferences_locale_upgrade",
        TestDatabaseOptions::migrations_through("20261124051201"),
        |db: Arc<TestDatabase>| async move {
            let former = random_uuid();
            let english = random_uuid();

            db.sql(&format!(
                "insert into auth.users(id,email) values
          ({},'former@example.invalid'),({},'english@example.invalid');
          insert into public.user_roles(user_id,role) values
          ({},'lecturer'),({},'lecturer');",
                q(&former),
                q(&english),
                q(&former),
                q(&english),
            ))
            .await?;

            let save = |id: String, language: &'static str| {
                let db = db.clone();
                async move {
                    let payload = json!({
                        "language": language,
                        "theme": "dark",
                        "sidebar_collapsed": true,
                    });
                    db.actor_json(
                        &id,
                        &format!(
                            "select public.save_ui_preferences({}::jsonb)",
                            q(&payload.to_string())
                        ),
                    )
                    .await
                }
            };
            let read = |id: String| {
                let db = db.clone();
                async move { db.actor_json(&id, "select public.ui_preferences()").await }
            };

            let previous = save(former.clone(), "de-CH").await?;
            assert_eq!(previous["language"], "de-CH");
            let preferred = save(english.clone(), "en").await?;

            db.sql(read_migration_text(
                "20261124055542_restore_bilingual_account_locale.sql",
            )?)
            .await?;

            let mut expected_former = previous.clone();
            expected_former["language"] = json!("de");
            assert_eq!(read(former.clone()).await?, expected_former);
            assert_eq!(read(english).await?, preferred);
            assert_rejects_with(
                save(former.clone(), "de-CH").await,
                "Invalid UI preferences",
            );
            assert_eq!(save(former, "en").await?["language"], "en");

            println!(
                "PASS UI locale upgrade preserves settings, maps Swiss German to German, and retains English"
            );
            Ok(())
        },
    )
    .await
    .expect("db_ui_preferences_locale_upgrade failed");
}
