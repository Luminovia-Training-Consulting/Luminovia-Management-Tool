//! Ported from `scripts/academy-mail-transport-db-tests.mjs`.
//! Scoped academy SMTP settings and single-use connection-test claims on isolated Vault.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

fn smtp_fixture() -> Value {
    json!({
        "enabled": true,
        "host": "smtp.example.com",
        "port": 465,
        "security": "implicit_tls",
        "sender_email": "sender@example.com",
        "sender_name": "Fictional Academy",
        "username": "fixture@example.com",
        "password": "Fictional relay fixture only",
    })
}

fn save_args(version: i64, smtp: &Value, imap: &Value) -> String {
    format!(
        "{version},{},{}",
        q(&smtp.to_string()),
        q(&imap.to_string())
    )
}

fn rpc_sql(name: &str, args: &str, method: &str, path: &str) -> String {
    format!(
        "
      set local request.path={};
      set local request.method={};
      select public.require_portal_access();
      select to_jsonb(public.{name}({args}))",
        q(&format!("/rpc/{path}")),
        q(method),
    )
}

async fn actor_rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &str,
    method: &str,
    path: &str,
) -> Result<Value, QaError> {
    let raw = db.actor(who, &rpc_sql(name, args, method, path)).await?;
    let data: Value = serde_json::from_str(&raw)?;
    let academy = ContractValidator::academy();
    if let Ok(schema) = academy.rpc_response_schema(name, 200) {
        academy.validate_against(schema, &data)?;
    }
    Ok(data)
}

async fn service_rpc(
    db: &TestDatabase,
    name: &str,
    args: &str,
    method: &str,
    path: &str,
) -> Result<Value, QaError> {
    let raw = db
        .sql(&format!(
            "begin;set local role service_role;
        set local request.jwt.claims='{{\"role\":\"service_role\"}}';
        {};commit;",
            rpc_sql(name, args, method, path),
        ))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn run_academy_mail_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_mail", move |db| async move {
        let edition = edition_owned.as_str();
        let admin = random_uuid();
        let manager = random_uuid();
        let learner = random_uuid();
        let outsider = random_uuid();
        let unconfirmed = random_uuid();
        let now = now_ms();

        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "bd".repeat(20),
            issued_at: date_offset(now, -10.0)?,
            starts_at: date_offset(now, -9.0)?,
            expires_at: date_offset(now, 2.0)?,
            grace_until: date_offset(now, 4.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 25,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 55,
            },
        };
        let key = AcademyKeyPair::generate()?;
        let envelope = sign_academy_licence(&terms, &key.signing_key)?;
        let expected = AcademyExpected::from(&terms);

        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: envelope.clone(),
                public_key: key.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;
        configure_academy_course_access(
            &db,
            &AcademyCourseAccessOptions {
                envelope: envelope.clone(),
                public_key: key.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                enabled: true,
                release_pdf_brand: None,
            },
        )
        .await?;

        let users = [
            (&admin, "admin"),
            (&manager, "management"),
            (&learner, "participant"),
            (&outsider, "client"),
            (&unconfirmed, "admin"),
        ];
        let auth_values = users
            .iter()
            .map(|(id, _)| {
                let confirmed = if *id == &unconfirmed {
                    "null"
                } else {
                    "now()"
                };
                format!("({},{},{confirmed})", q(id), q(&format!("{id}@example.invalid")))
            })
            .collect::<Vec<_>>()
            .join(",");
        let role_values = users
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values
        {auth_values};
      insert into public.user_roles(user_id,role) values
        {role_values};"
        ))
        .await?;

        let smtp = smtp_fixture();
        let disabled_imap = json!({ "enabled": false });
        let enabled_imap = json!({ "enabled": true });

        let read = || actor_rpc(&db, &admin, "get_mail_configuration", "", "POST", "get_mail_configuration");
        let queue = || {
            actor_rpc(
                &db,
                &admin,
                "queue_mail_connection_test",
                "'smtp'",
                "POST",
                "queue_mail_connection_test",
            )
        };
        let claim = |id: &str| {
            let db = &db;
            let arg = q(id);
            async move {
                service_rpc(
                    db,
                    "claim_mail_connection_test",
                    &arg,
                    "POST",
                    "claim_mail_connection_test",
                )
                .await
            }
        };

        assert_eq!(read().await?["smtp"]["enabled"], false);
        for who in [&manager, &learner, &outsider, &unconfirmed] {
            assert_err_matches(
                actor_rpc(
                    &db,
                    who,
                    "get_mail_configuration",
                    "",
                    "POST",
                    "get_mail_configuration",
                )
                .await,
                "42501",
            );
            assert_err_matches(
                db.actor(who, "select public.get_mail_configuration()").await,
                "42501",
            );
        }

        assert_err_matches(
            actor_rpc(
                &db,
                &admin,
                "get_mail_configuration",
                "",
                "GET",
                "get_mail_configuration",
            )
            .await,
            "42501",
        );
        assert_err_matches(
            actor_rpc(
                &db,
                &admin,
                "get_mail_configuration",
                "",
                "POST",
                "get_mail_configuration_extra",
            )
            .await,
            "42501",
        );
        assert_err_matches(
            actor_rpc(
                &db,
                &admin,
                "get_mail_delivery_transport",
                "",
                "POST",
                "get_mail_delivery_transport",
            )
            .await,
            "42501",
        );
        assert_err_matches(
            service_rpc(
                &db,
                "get_mail_configuration",
                "",
                "POST",
                "get_mail_configuration",
            )
            .await,
            "42501",
        );
        assert_err_matches(
            service_rpc(
                &db,
                "get_mail_delivery_transport",
                "",
                "GET",
                "get_mail_delivery_transport",
            )
            .await,
            "42501",
        );
        assert_err_matches(
            actor_rpc(
                &db,
                &admin,
                "save_mail_configuration",
                &save_args(0, &smtp, &enabled_imap),
                "POST",
                "save_mail_configuration",
            )
            .await,
            "42501",
        );
        assert_err_matches(
            actor_rpc(
                &db,
                &admin,
                "queue_mail_connection_test",
                "'imap'",
                "POST",
                "queue_mail_connection_test",
            )
            .await,
            "42501",
        );

        let saved = actor_rpc(
            &db,
            &admin,
            "save_mail_configuration",
            &save_args(0, &smtp, &disabled_imap),
            "POST",
            "save_mail_configuration",
        )
        .await?;
        assert_eq!(saved["version"], 1);
        assert_eq!(saved["smtp"]["enabled"], true);
        assert_eq!(saved["smtp"]["credentials_configured"], true);
        assert!(
            saved["smtp"]
                .as_object()
                .is_some_and(|obj| !obj.contains_key("username") && !obj.contains_key("password"))
        );

        assert_err_matches(
            actor_rpc(
                &db,
                &admin,
                "save_mail_configuration",
                &save_args(0, &smtp, &disabled_imap),
                "POST",
                "save_mail_configuration",
            )
            .await,
            "PT409",
        );

        let transport = service_rpc(
            &db,
            "get_mail_delivery_transport",
            "",
            "POST",
            "get_mail_delivery_transport",
        )
        .await?;
        assert_eq!(transport["username"], smtp["username"]);
        assert_eq!(transport["password"], smtp["password"]);
        assert_eq!(transport["sender_name"], smtp["sender_name"]);

        let id_val = queue().await?;
        let id = id_val
            .as_str()
            .ok_or_else(|| QaError::new("expected test request UUID"))?;
        assert_err_matches(
            actor_rpc(
                &db,
                &admin,
                "claim_mail_connection_test",
                &q(id),
                "POST",
                "claim_mail_connection_test",
            )
            .await,
            "42501",
        );

        let claimed = claim(id).await?;
        assert_eq!(claimed["protocol"], "smtp");
        assert_eq!(claimed["password"], smtp["password"]);
        assert_eq!(
            service_rpc(
                &db,
                "complete_mail_connection_test",
                &format!("{},true,null", q(id)),
                "POST",
                "complete_mail_connection_test",
            )
            .await?,
            true
        );
        assert_eq!(
            claim(id).await?,
            json!({ "status": "failed", "error_code": "configuration_changed" })
        );
        assert_eq!(read().await?["smtp"]["last_test"]["status"], "succeeded");

        let revoked_test_val = queue().await?;
        let revoked_test = revoked_test_val
            .as_str()
            .ok_or_else(|| QaError::new("expected revoked_test UUID"))?;
        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='admin';
      insert into public.user_roles(user_id,role) values({},'lecturer');",
            q(&admin),
            q(&admin),
        ))
        .await?;
        assert_eq!(
            claim(revoked_test).await?,
            json!({ "status": "failed", "error_code": "configuration_changed" })
        );
        assert_err_matches(read().await, "42501");

        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values({},'admin');",
            q(&admin),
        ))
        .await?;
        let pending_at_grace_val = queue().await?;
        let pending_at_grace = pending_at_grace_val
            .as_str()
            .ok_or_else(|| QaError::new("expected pending_at_grace UUID"))?;

        let grace = AcademyTerms {
            issued_at: date_offset(now, -8.0)?,
            starts_at: date_offset(now, -7.5)?,
            expires_at: date_offset(now, -1.0)?,
            ..terms.clone()
        };
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&serde_json::to_string(&grace)?)
        ))
        .await?;
        assert_eq!(read().await?["smtp"]["enabled"], true);
        assert_eq!(
            service_rpc(
                &db,
                "get_mail_delivery_transport",
                "",
                "POST",
                "get_mail_delivery_transport",
            )
            .await?["enabled"],
            true
        );
        assert_err_matches(
            actor_rpc(
                &db,
                &admin,
                "save_mail_configuration",
                &save_args(1, &smtp, &disabled_imap),
                "POST",
                "save_mail_configuration",
            )
            .await,
            "42501",
        );
        assert_err_matches(
            db.actor(
                &admin,
                &format!(
                    "select public.save_mail_configuration({})",
                    save_args(1, &smtp, &disabled_imap)
                ),
            )
            .await,
            "42501",
        );
        assert_err_matches(queue().await, "42501");
        assert_eq!(
            claim(pending_at_grace).await?,
            json!({ "status": "failed", "error_code": "configuration_changed" })
        );

        let expired = AcademyTerms {
            issued_at: date_offset(now, -7.0)?,
            starts_at: date_offset(now, -6.5)?,
            grace_until: date_offset(now, -0.5)?,
            ..grace
        };
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&serde_json::to_string(&expired)?)
        ))
        .await?;
        assert_err_matches(read().await, "42501");
        assert_eq!(
            service_rpc(
                &db,
                "get_mail_delivery_transport",
                "",
                "POST",
                "get_mail_delivery_transport",
            )
            .await?,
            json!({ "enabled": false, "version": 1 })
        );

        println!(
            "PASS {edition} SMTP scope, Vault, safe test claim, revoke, read-only grace and licence expiry"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_mail_transport_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_mail_transport_self_hosted") {
        return;
    }
    run_academy_mail_edition("customer-self-hosted")
        .await
        .expect("db_academy_mail_transport_self_hosted failed");
}

#[tokio::test]
async fn db_academy_mail_transport_managed() {
    if !qa::require_portal_test_mode("db_academy_mail_transport_managed") {
        return;
    }
    run_academy_mail_edition("customer-managed")
        .await
        .expect("db_academy_mail_transport_managed failed");
}
