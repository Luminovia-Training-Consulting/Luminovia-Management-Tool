//! Ported from `scripts/mail-settings-db-tests.mjs`.
//! Isolated PostgreSQL authorization and Vault tests for SMTP/IMAP Administration; never contacts a provider.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

const MAIL_VALIDATED_RPCS: [&str; 3] = [
    "get_mail_configuration",
    "save_mail_configuration",
    "queue_mail_connection_test",
];

fn format_rpc_args(args: &[Value]) -> String {
    args.iter()
        .map(|value| match value {
            Value::Null => "null".to_owned(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::String(s) => q(s),
            Value::Array(_) | Value::Object(_) => q(&value.to_string()),
        })
        .collect::<Vec<_>>()
        .join(",")
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[Value]) -> Result<Value, QaError> {
    let raw = db
        .actor(
            who,
            &format!("select to_jsonb(public.{name}({}))", format_rpc_args(args)),
        )
        .await?;
    let payload: Value = serde_json::from_str(&raw)?;
    if MAIL_VALIDATED_RPCS.contains(&name) {
        ContractValidator::portal().validate_rpc_response(name, 200, &payload)?;
    }
    Ok(payload)
}

async fn service_rpc(db: &TestDatabase, name: &str, args: &[Value]) -> Result<Value, QaError> {
    let claims = json!({ "role": "service_role" }).to_string();
    let raw = db
        .sql(&format!(
            "begin;set local role service_role;set local request.jwt.claims={};select to_jsonb(public.{name}({}));commit;",
            q(&claims),
            format_rpc_args(args),
        ))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[tokio::test]
async fn db_mail_settings() {
    if !qa::require_portal_test_mode("db_mail_settings") {
        return;
    }

    with_default_test_database("mail_settings_test", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let client = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values('{admin}','admin@example.invalid'),('{manager}','manager@example.invalid'),('{lecturer}','lecturer@example.invalid'),('{client}','client@example.invalid');insert into public.user_roles(user_id,role) values('{admin}','admin'),('{manager}','management'),('{lecturer}','lecturer'),('{client}','client');",
        ))
        .await?;

        let mut checks = 0_usize;

        // Mail settings are default-off, admin-only and never return stored credentials
        let initial = rpc(&db, &admin, "get_mail_configuration", &[]).await?;
        assert_eq!(initial["version"], 0);
        assert_eq!(initial["smtp"]["enabled"], false);
        assert_eq!(initial["smtp"]["credentials_configured"], false);
        assert_eq!(initial["imap"]["enabled"], false);
        assert!(
            initial["smtp"]
                .as_object()
                .is_some_and(|obj| !obj.contains_key("password") && !obj.contains_key("username"))
        );
        assert_err_matches(
            rpc(&db, &manager, "get_mail_configuration", &[]).await,
            "42501",
        );
        assert_err_matches(
            rpc(&db, &lecturer, "get_mail_configuration", &[]).await,
            "42501",
        );
        assert_err_matches(
            rpc(&db, &admin, "get_mail_delivery_transport", &[]).await,
            "42501",
        );
        checks += 1;
        println!("PASS Mail settings are default-off, admin-only and never return stored credentials");

        let smtp = json!({
            "enabled": true,
            "host": "smtp.example.com",
            "port": 2525,
            "security": "starttls",
            "sender_email": "no-reply@example.com",
            "sender_name": "Fictional Portal",
            "username": "fictional-smtp-account",
            "password": "Fictional-Provider-Password-123!",
        });
        let imap = json!({
            "enabled": false,
            "host": "imap.example.com",
            "port": 993,
            "security": "implicit_tls",
            "username": "",
            "password": "",
        });

        // Non-admin roles cannot read or change SMTP settings
        for who in [&manager, &lecturer, &client] {
            assert_err_matches(
                rpc(&db, who, "get_mail_configuration", &[]).await,
                "42501",
            );
            assert_err_matches(
                rpc(
                    &db,
                    who,
                    "save_mail_configuration",
                    &[json!(0), smtp.clone(), imap.clone()],
                )
                .await,
                "42501",
            );
            assert_err_matches(
                rpc(&db, who, "queue_mail_connection_test", &[json!("smtp")]).await,
                "42501",
            );
        }
        assert_eq!(
            rpc(&db, &admin, "get_mail_configuration", &[]).await?["version"],
            0
        );
        checks += 1;
        println!("PASS Non-admin roles cannot read or change SMTP settings");

        // SMTP settings store Vault credentials with optimistic versioning and no secret readback
        let saved = rpc(
            &db,
            &admin,
            "save_mail_configuration",
            &[json!(0), smtp.clone(), imap.clone()],
        )
        .await?;
        assert_eq!(saved["version"], 1);
        assert_eq!(saved["smtp"]["enabled"], true);
        assert_eq!(saved["smtp"]["port"], 2525);
        assert_eq!(saved["smtp"]["security"], "starttls");
        assert_eq!(saved["smtp"]["credentials_configured"], true);
        assert!(
            saved["smtp"]
                .as_object()
                .is_some_and(|obj| !obj.contains_key("username") && !obj.contains_key("password"))
        );
        assert!(
            !saved
                .to_string()
                .contains("Fictional-Provider-Password-123!")
        );
        assert_err_matches(
            rpc(
                &db,
                &manager,
                "save_mail_configuration",
                &[json!(1), smtp.clone(), imap.clone()],
            )
            .await,
            "42501",
        );
        assert_err_matches(
            rpc(
                &db,
                &admin,
                "save_mail_configuration",
                &[json!(1), Value::Null, imap.clone()],
            )
            .await,
            "22023",
        );
        assert_err_matches(
            rpc(
                &db,
                &admin,
                "save_mail_configuration",
                &[json!(0), smtp.clone(), imap.clone()],
            )
            .await,
            "PT409",
        );

        let mut smtp_extra = smtp.clone();
        smtp_extra["extra"] = json!("ignored");
        assert_err_matches(
            rpc(
                &db,
                &admin,
                "save_mail_configuration",
                &[json!(1), smtp_extra, imap.clone()],
            )
            .await,
            "22023",
        );

        let mut smtp_loopback = smtp.clone();
        smtp_loopback["host"] = json!("127.0.0.1");
        assert_err_matches(
            rpc(
                &db,
                &admin,
                "save_mail_configuration",
                &[json!(1), smtp_loopback, imap.clone()],
            )
            .await,
            "22023",
        );

        let mut smtp_bad_port = smtp.clone();
        smtp_bad_port["port"] = json!(65536);
        assert_err_matches(
            rpc(
                &db,
                &admin,
                "save_mail_configuration",
                &[json!(1), smtp_bad_port, imap],
            )
            .await,
            "22023",
        );
        assert_err_matches(
            rpc(&db, &admin, "get_mail_delivery_transport", &[]).await,
            "42501",
        );

        let transport = service_rpc(&db, "get_mail_delivery_transport", &[]).await?;
        assert_eq!(transport["enabled"], true);
        assert_eq!(transport["host"], smtp["host"]);
        assert_eq!(transport["username"], smtp["username"]);
        assert_eq!(transport["password"], smtp["password"]);
        checks += 1;
        println!(
            "PASS SMTP settings store Vault credentials with optimistic versioning and no secret readback"
        );

        // Connection tests are version-bound, auditable and service-role-only
        let test_id_val = rpc(&db, &admin, "queue_mail_connection_test", &[json!("smtp")]).await?;
        let test_id = test_id_val
            .as_str()
            .ok_or_else(|| QaError::new("expected testId string"))?
            .to_owned();
        assert!(
            test_id.len() == 36
                && test_id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b'-'),
            "expected UUID-shaped test_id, got {test_id}"
        );
        assert_err_matches(
            rpc(&db, &manager, "queue_mail_connection_test", &[json!("smtp")]).await,
            "42501",
        );
        assert_err_matches(
            rpc(&db, &admin, "queue_mail_connection_test", &[json!("imap")]).await,
            "22023",
        );
        assert_err_matches(
            rpc(&db, &admin, "queue_mail_connection_test", &[Value::Null]).await,
            "22023",
        );
        assert_err_matches(
            rpc(
                &db,
                &admin,
                "claim_mail_connection_test",
                &[json!(test_id.clone())],
            )
            .await,
            "42501",
        );

        let credentials =
            service_rpc(&db, "claim_mail_connection_test", &[json!(test_id.clone())]).await?;
        assert_eq!(credentials["status"], "running");
        assert_eq!(credentials["protocol"], "smtp");
        assert_eq!(credentials["username"], smtp["username"]);
        assert_eq!(credentials["password"], smtp["password"]);
        assert_err_matches(
            service_rpc(
                &db,
                "complete_mail_connection_test",
                &[json!(test_id.clone()), json!(false), Value::Null],
            )
            .await,
            "22023",
        );
        assert_eq!(
            service_rpc(
                &db,
                "complete_mail_connection_test",
                &[json!(test_id), json!(true), Value::Null],
            )
            .await?,
            json!(true)
        );

        let saved_after = rpc(&db, &admin, "get_mail_configuration", &[]).await?;
        assert_eq!(saved_after["smtp"]["last_test"]["status"], "succeeded");
        let audits: i64 = db
            .sql(&format!(
                "select count(*) from private.mail_configuration_audit where actor_id='{admin}'"
            ))
            .await?
            .parse()
            .map_err(|err| QaError::new(format!("invalid audit count: {err}")))?;
        assert!(audits >= 3);
        checks += 1;
        println!("PASS Connection tests are version-bound, auditable and service-role-only");

        println!("PASS: {checks} isolated mail transport database groups.");
        Ok(())
    })
    .await
    .expect("db_mail_settings failed");
}
