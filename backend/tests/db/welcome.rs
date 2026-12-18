//! Ported from `scripts/welcome-db-tests.mjs`.
//! Real PostgreSQL own-only, versioned onboarding progress and denial checks.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::util::{random_uuid, read_migration_text};

async fn get_welcome_progress(db: &TestDatabase, id: &str) -> Result<Value, QaError> {
    let result = db
        .actor_json(id, "select public.get_welcome_progress()")
        .await?;
    assert_lms_response("get_welcome_progress", &result)?;
    Ok(result)
}

async fn save_welcome_progress(
    db: &TestDatabase,
    id: &str,
    step: &str,
    status: &str,
    version: i64,
) -> Result<Value, QaError> {
    let result = db
        .actor_json(
            id,
            &format!(
                "select public.save_welcome_progress({},{},{version})",
                q(step),
                q(status),
            ),
        )
        .await?;
    assert_lms_response("save_welcome_progress", &result)?;
    Ok(result)
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn assert_err_pt409_changed<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected failure matching PT409.*Welcome progress changed");
    let msg = err.to_string();
    let idx = msg
        .find("PT409")
        .unwrap_or_else(|| panic!("expected PT409 in error, got: {msg}"));
    assert!(
        msg[idx..].contains("Welcome progress changed"),
        "expected 'Welcome progress changed' after PT409, got: {msg}"
    );
}

#[tokio::test]
async fn db_welcome_test() {
    if !qa::require_portal_test_mode("db_welcome_test") {
        return;
    }

    with_default_test_database("welcome_test", |db| async move {
        let first = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let inactive = random_uuid();

        let users_values = [&first, &peer, &admin, &inactive]
            .into_iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_values};insert into public.user_roles(user_id,role) values('{first}','lecturer'),('{peer}','lecturer'),('{admin}','admin');update public.profiles set active=false where id='{inactive}'",
        ))
        .await?;

        let mut checks = 0_usize;

        // First-login state is complete without creating a record or mutating another user
        assert_eq!(
            get_welcome_progress(&db, &first).await?,
            json!({
                "step": "welcome",
                "status": "active",
                "version": 0,
            })
        );
        assert_eq!(
            db.sql("select count(*) from private.welcome_progress")
                .await?,
            "0"
        );
        checks += 1;
        println!("PASS First-login state is complete without creating a record or mutating another user");

        // Progress resumes, pauses, skips, completes and restarts with server-confirmed versions
        assert_eq!(
            save_welcome_progress(&db, &first, "profile", "active", 0).await?,
            json!({
                "step": "profile",
                "status": "active",
                "version": 1,
            })
        );
        assert_eq!(
            get_welcome_progress(&db, &first).await?,
            json!({
                "step": "profile",
                "status": "active",
                "version": 1,
            })
        );
        assert_eq!(
            save_welcome_progress(&db, &first, "jobs", "paused", 1).await?,
            json!({
                "step": "jobs",
                "status": "paused",
                "version": 2,
            })
        );
        assert_eq!(
            save_welcome_progress(&db, &first, "jobs", "active", 2).await?,
            json!({
                "step": "jobs",
                "status": "active",
                "version": 3,
            })
        );
        assert_eq!(
            save_welcome_progress(&db, &first, "jobs", "skipped", 3).await?["status"],
            "skipped"
        );
        assert_eq!(
            save_welcome_progress(&db, &first, "welcome", "active", 4).await?["step"],
            "welcome"
        );
        assert_eq!(
            save_welcome_progress(&db, &first, "finish", "completed", 5).await?["status"],
            "completed"
        );
        assert_eq!(
            save_welcome_progress(&db, &first, "welcome", "active", 6).await?,
            json!({
                "step": "welcome",
                "status": "active",
                "version": 7,
            })
        );
        checks += 1;
        println!(
            "PASS Progress resumes, pauses, skips, completes and restarts with server-confirmed versions"
        );

        // Peer and administrator have separate own progress and no private table bypass
        assert_eq!(
            get_welcome_progress(&db, &peer).await?,
            json!({
                "step": "welcome",
                "status": "active",
                "version": 0,
            })
        );
        assert_eq!(
            get_welcome_progress(&db, &admin).await?,
            json!({
                "step": "welcome",
                "status": "active",
                "version": 0,
            })
        );
        for who in [&peer, &admin] {
            assert_err_matches(
                db.actor(who, "select * from private.welcome_progress").await,
                "permission denied",
            );
            assert_err_matches(
                db.actor(
                    who,
                    &format!("update private.welcome_progress set step='finish' where user_id='{first}'"),
                )
                .await,
                "permission denied",
            );
        }
        assert_eq!(get_welcome_progress(&db, &first).await?["version"], 7);
        checks += 1;
        println!("PASS Peer and administrator have separate own progress and no private table bypass");

        // Stale tabs and simultaneous first writes cannot overwrite a committed step
        assert_err_pt409_changed(save_welcome_progress(&db, &first, "files", "active", 1).await);
        assert_err_pt409_changed(save_welcome_progress(&db, &first, "files", "active", 0).await);
        let (r1, r2) = tokio::join!(
            save_welcome_progress(&db, &peer, "profile", "active", 0),
            save_welcome_progress(&db, &peer, "calendar", "active", 0),
        );
        let outcomes = [r1, r2];
        assert_eq!(outcomes.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(outcomes.iter().filter(|result| result.is_err()).count(), 1);
        assert_eq!(get_welcome_progress(&db, &peer).await?["version"], 1);
        checks += 1;
        println!("PASS Stale tabs and simultaneous first writes cannot overwrite a committed step");

        // Invalid input and inactive or unauthenticated actors are rejected
        for (step, status, version) in [
            ("../../admin", "active", 7),
            ("security", "active", 7),
            ("profile", "unknown", 7),
            ("files", "active", -1),
            ("files", "active", 2_147_483_647),
        ] {
            assert_err_matches(
                save_welcome_progress(&db, &first, step, status, version).await,
                "Invalid welcome progress",
            );
        }
        assert_err_matches(
            get_welcome_progress(&db, &inactive).await,
            "Active account required",
        );
        assert_err_matches(
            save_welcome_progress(&db, &inactive, "profile", "active", 0).await,
            "Active account required",
        );
        assert_err_matches(
            db.sql("set role anon;select public.get_welcome_progress()")
                .await,
            "permission denied",
        );
        assert_err_matches(
            db.sql("set role authenticated;select public.get_welcome_progress()")
                .await,
            "Active account required",
        );
        checks += 1;
        println!("PASS Invalid input and inactive or unauthenticated actors are rejected");

        // Guide progress cannot grant a role, permission or contract acceptance
        save_welcome_progress(&db, &first, "administration", "active", 7).await?;
        assert_eq!(
            db.sql(&format!(
                "select string_agg(role,',') from public.user_roles where user_id='{first}'"
            ))
            .await?,
            "lecturer"
        );
        assert_eq!(
            db.actor(&first, "select private.has_permission('users.manage')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.contract_acceptances where user_id='{first}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(
                "select relrowsecurity from pg_class where oid='private.welcome_progress'::regclass"
            )
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(
                "select has_table_privilege('authenticated','private.welcome_progress','SELECT')"
            )
            .await?,
            "f"
        );
        checks += 1;
        println!("PASS Guide progress cannot grant a role, permission or contract acceptance");

        println!("\n{checks} welcome-guide PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_welcome_test failed");
}

// Exercise the real forward upgrade with retained legacy progress, not only a
// database created after the no-MFA contract was introduced.
#[tokio::test]
async fn db_welcome_upgrade() {
    if !qa::require_portal_test_mode("db_welcome_upgrade") {
        return;
    }

    with_test_database(
        "welcome_upgrade",
        TestDatabaseOptions::migrations_through("20261117120001"),
        |db| async move {
            let user = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id, email)
             values ('{user}', 'upgrade@example.invalid');
            insert into private.welcome_progress(user_id, step, status, version)
            values ('{user}', 'security', 'paused', 9)"
            ))
            .await?;
            let migration =
                read_migration_text("20261117130021_remove_mfa_and_assurance_gates.sql")?;
            db.sql(migration).await?;
            assert_eq!(
                db.actor_json(&user, "select public.get_welcome_progress()")
                    .await?,
                json!({ "step": "profile", "status": "paused", "version": 10 })
            );
            assert_err_matches(
                db.actor(
                    &user,
                    "select public.save_welcome_progress('security','active',10)",
                )
                .await,
                "Invalid welcome progress",
            );
            println!(
                "PASS Legacy security progress upgrades to profile; the removed step is rejected"
            );
            Ok(())
        },
    )
    .await
    .expect("db_welcome_upgrade failed");
}
