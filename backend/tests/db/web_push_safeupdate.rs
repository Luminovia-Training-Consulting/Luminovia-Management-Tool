//! Ported from `scripts/web-push-safeupdate-db-tests.mjs`.
//! Actual Supabase safeupdate library regression for service-only Push setup.

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{random_uuid, read_migration_text};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::SigningKey;
use serde_json::json;
use std::future::Future;
use std::str::FromStr;
use tokio::process::Command;

/// A valid public P-256 key without retained or operational VAPID material.
fn p256_public_key() -> Result<String, QaError> {
    let signing = loop {
        let mut raw = [0_u8; 32];
        getrandom::fill(&mut raw).map_err(|e| QaError::new(format!("random key: {e}")))?;
        if let Ok(k) = SigningKey::from_slice(&raw) {
            break k;
        }
    };
    let point = signing.verifying_key().to_sec1_point(false);
    Ok(URL_SAFE_NO_PAD.encode(point.as_bytes()))
}

fn random_auth_b64url() -> Result<String, QaError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| QaError::new(format!("random auth: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn extract_configure_web_push(source: &str) -> Option<&str> {
    let start = source.find("create function private.configure_web_push(")?;
    let tail = &source[start..];
    let end_rel = tail.find("end;$$;")?;
    Some(&tail[..end_rel + "end;$$;".len()])
}

fn extract_sqlstate(stderr: &str) -> Option<String> {
    for line in stderr.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("ERROR:") {
            let after_ws = rest.trim_start();
            let bytes = after_ws.as_bytes();
            if bytes.len() >= 6
                && bytes[5] == b':'
                && bytes[..5]
                    .iter()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                return Some(after_ws[..5].to_owned());
            }
        }
    }
    None
}

async fn guarded(db: &TestDatabase, statement: &str, role: &str) -> Result<String, QaError> {
    let script = format!(
        "load '$libdir/safeupdate';set safeupdate.enabled=on;begin;set local role {role};{statement};commit;"
    );
    let output = Command::new("docker")
        .args([
            "exec",
            db.container(),
            "psql",
            "-U",
            "supabase_admin",
            "-d",
            db.database(),
            "-X",
            "-qAt",
            "-v",
            "ON_ERROR_STOP=1",
            "-v",
            "VERBOSITY=verbose",
            "-c",
            &script,
        ])
        .output()
        .await?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !output.status.success() {
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        let code = extract_sqlstate(&msg);
        return Err(QaError::sql(code, msg));
    }
    Ok(stdout)
}

#[tokio::test]
async fn db_web_push_safeupdate() {
    if !crate::qa::require_portal_test_mode("db_web_push_safeupdate") {
        return;
    }

    with_default_test_database("push_safeupdate", |db| async move {
        if std::env::var("PORTAL_PUSH_SAFEUPDATE_VULNERABLE_CONTROL").ok().as_deref() == Some("1")
        {
            let source = read_migration_text("20261116091013_web_push_notifications.sql")?;
            let routine = extract_configure_web_push(source)
                .expect("The actual original configure routine must remain available");
            db.sql(&routine.replacen("create function", "create or replace function", 1))
                .await?;
        }

        let configure = |public_key: &str, enabled_sql: &str| {
            let db = db.clone();
            let stmt = format!("select public.configure_web_push({},{enabled_sql})", q(public_key));
            async move { guarded(&db, &stmt, "service_role").await }
        };
        let configuration = || {
            let db = db.clone();
            async move {
                db.sql_json("select to_jsonb(c)from private.push_configuration c where singleton=true")
                    .await
            }
        };
        let subscriptions = || {
            let db = db.clone();
            async move {
                db.sql_json(
                    "select coalesce(jsonb_agg(to_jsonb(s)order by s.id),'[]')from private.push_subscriptions s",
                )
                .await
            }
        };

        let owner = random_uuid();
        let peer = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id, email)
             values ({owner}, {owner_email}),
                    ({peer}, {peer_email});
            insert into public.user_roles(user_id, role)
            values ({owner}, 'lecturer'),
                   ({peer}, 'lecturer');",
            owner = q(&owner),
            owner_email = q(&format!("{owner}@example.invalid")),
            peer = q(&peer),
            peer_email = q(&format!("{peer}@example.invalid")),
        ))
        .await?;

        let public_a = p256_public_key()?;
        let public_b = p256_public_key()?;
        let mut checks: usize = 0;

        async fn check<F, Fut>(checks: &mut usize, name: &str, f: F) -> Result<(), QaError>
        where
            F: FnOnce() -> Fut,
            Fut: Future<Output = Result<(), QaError>>,
        {
            f().await?;
            *checks += 1;
            println!("PASS {name}");
            Ok(())
        }

        check(
            &mut checks,
            "The actual loaded safeupdate hook is enabled and rejects an unrestricted UPDATE with21000",
            || async {
                assert_eq!(guarded(&db, "show safeupdate.enabled", "service_role").await?, "on");
                let err = guarded(
                    &db,
                    "update private.push_configuration set enabled=false",
                    "supabase_admin",
                )
                .await
                .expect_err("expected 21000");
                assert!(err.matches("21000"), "expected 21000, got {err}");
                assert_eq!(
                    configuration().await?,
                    json!({
                        "singleton": true,
                        "enabled": false,
                        "public_key": null,
                    })
                );
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "Service-only first configuration succeeds with safeupdate enabled",
            || async {
                configure(&public_a, "true").await?;
                assert_eq!(
                    configuration().await?,
                    json!({
                        "singleton": true,
                        "enabled": true,
                        "public_key": public_a,
                    })
                );
                Ok(())
            },
        )
        .await?;

        let register = |who: &str, label: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let label = label.to_owned();
            async move {
                let subscription = json!({
                    "endpoint": format!("https://fcm.googleapis.com/fcm/send/fictional-{}", random_uuid()),
                    "keys": {
                        "p256dh": p256_public_key()?,
                        "auth": random_auth_b64url()?,
                    },
                });
                db.actor(
                    &who,
                    &format!(
                        "select public.register_push_device({}::jsonb,{},{})",
                        q(&subscription.to_string()),
                        q(&random_uuid()),
                        q(&label),
                    ),
                )
                .await
            }
        };

        let first = register(&owner, "Fictional active owner").await?;
        let second = register(&peer, "Fictional active peer").await?;
        let inactive = register(&owner, "Fictional removed device").await?;
        db.actor(
            &owner,
            &format!("select public.remove_push_device({})", q(&inactive)),
        )
        .await?;

        check(
            &mut checks,
            "Same-key configuration preserves every active and inactive subscription byte",
            || async {
                let before = subscriptions().await?;
                configure(&public_a, "true").await?;
                assert_eq!(subscriptions().await?, before);
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "Key rotation invalidates active subscriptions and preserves inactive device history exactly",
            || async {
                let before = subscriptions().await?;
                configure(&public_b, "true").await?;
                let after = subscriptions().await?;
                assert_eq!(
                    configuration().await?,
                    json!({
                        "singleton": true,
                        "enabled": true,
                        "public_key": public_b,
                    })
                );
                let before_arr = before
                    .as_array()
                    .ok_or_else(|| QaError::new("Expected subscriptions array"))?;
                let after_arr = after
                    .as_array()
                    .ok_or_else(|| QaError::new("Expected subscriptions array"))?;
                for prior in before_arr {
                    let current = after_arr
                        .iter()
                        .find(|row| row["id"] == prior["id"])
                        .expect("matching subscription row must exist");
                    if prior["active"] == true {
                        assert_eq!(current["active"], false);
                        let prior_gen = prior["consent_generation"]
                            .as_i64()
                            .expect("prior consent_generation");
                        assert_eq!(current["consent_generation"].as_i64(), Some(prior_gen + 1));
                        let mut normalized = current.clone();
                        normalized["active"] = json!(true);
                        normalized["updated_at"] = prior["updated_at"].clone();
                        normalized["consent_generation"] = prior["consent_generation"].clone();
                        assert_eq!(&normalized, prior);
                        let cur_ts = jiff::Timestamp::from_str(
                            current["updated_at"].as_str().expect("current updated_at"),
                        )
                        .map_err(|e| QaError::new(e.to_string()))?;
                        let prior_ts = jiff::Timestamp::from_str(
                            prior["updated_at"].as_str().expect("prior updated_at"),
                        )
                        .map_err(|e| QaError::new(e.to_string()))?;
                        assert!(cur_ts >= prior_ts);
                    } else {
                        assert_eq!(current, prior);
                    }
                }
                assert_eq!(
                    after_arr.iter().filter(|row| row["active"] == true).count(),
                    0
                );
                assert!(after_arr.iter().any(|row| row["id"] == first));
                assert!(after_arr.iter().any(|row| row["id"] == second));
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "Disabling with the same key preserves subscriptions and denies new registration",
            || async {
                register(&owner, "Fictional fresh rotated device").await?;
                let before = subscriptions().await?;
                configure(&public_b, "false").await?;
                assert_eq!(
                    configuration().await?,
                    json!({
                        "singleton": true,
                        "enabled": false,
                        "public_key": public_b,
                    })
                );
                assert_eq!(subscriptions().await?, before);
                let err = register(&owner, "Fictional disabled registration")
                    .await
                    .expect_err("expected 55000");
                assert!(err.matches("55000"), "expected 55000, got {err}");
                configure(&public_b, "true").await?;
                assert_eq!(subscriptions().await?, before);
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "Original key validation and service-only grants remain authoritative with the hook enabled",
            || async {
                let before = configuration().await?;
                let zero_key = URL_SAFE_NO_PAD.encode([0_u8; 65]);
                for value in ["malformed", zero_key.as_str()] {
                    let err = configure(value, "true")
                        .await
                        .expect_err("expected 22023");
                    assert!(err.matches("22023"), "expected 22023, got {err}");
                }
                let err = configure(&public_b, "null")
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "expected 22023, got {err}");

                for role in ["anon", "authenticated"] {
                    for signature in [
                        "public.configure_web_push(text,boolean)",
                        "private.configure_web_push(text,boolean)",
                    ] {
                        assert_eq!(
                            db.sql(&format!(
                                "select has_function_privilege({},{},'execute')",
                                q(role),
                                q(signature),
                            ))
                            .await?,
                            "f"
                        );
                    }
                    let err = guarded(
                        &db,
                        &format!("select public.configure_web_push({},true)", q(&public_b)),
                        role,
                    )
                    .await
                    .expect_err("expected 42501");
                    assert!(err.matches("42501"), "expected 42501, got {err}");
                }
                for signature in [
                    "public.configure_web_push(text,boolean)",
                    "private.configure_web_push(text,boolean)",
                ] {
                    assert_eq!(
                        db.sql(&format!(
                            "select has_function_privilege('service_role',{},'execute')",
                            q(signature),
                        ))
                        .await?,
                        "t"
                    );
                }
                assert_eq!(configuration().await?, before);
                Ok(())
            },
        )
        .await?;

        println!("{checks} actual safeupdate Web Push PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_web_push_safeupdate failed");
}
