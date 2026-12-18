//! Ported from `scripts/installation-edition-db-tests.mjs`.
//! Dedicated installation state and Data API boundary on disposable PostgreSQL databases.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

const CAPABILITY: &str = "select public.installation_capabilities()";

/// Match PostgREST's role/path/method settings without opening a service.
fn request(path: &str, method: &str) -> String {
    format!(
        "set local request.path={}; set local request.method={}; select public.require_portal_access();",
        q(path),
        q(method),
    )
}

fn provision(id: &str, edition: &str) -> String {
    format!(
        "select private.provision_customer_installation({}, {});",
        q(id),
        q(edition),
    )
}

fn install(terms: &Value) -> String {
    format!(
        "select private.apply_verified_installation_licence({}::jsonb);",
        q(&terms.to_string()),
    )
}

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

async fn service_request(
    db: &TestDatabase,
    operation: &str,
    statement: &str,
    method: &str,
    headers: &Value,
) -> Result<String, QaError> {
    db.sql(&format!(
        "begin;set local role service_role;\n        set local request.headers={};\n        {} {statement};commit;",
        q(&headers.to_string()),
        request(&format!("/rpc/{operation}"), method),
    ))
    .await
}

async fn assert_login_gate(db: &TestDatabase, enabled: bool) -> Result<(), QaError> {
    for operation in ["reserve_login_attempt", "human_login_profile_active"] {
        let attempt = service_request(db, operation, "select 1", "POST", &json!({})).await;
        if enabled {
            assert_eq!(attempt?, "1");
        } else {
            let err = attempt.expect_err("expected 42501 when login gate disabled");
            assert!(err.matches("42501"), "{err}");
        }
    }
    Ok(())
}

async fn assert_capabilities(
    db: &TestDatabase,
    id: &str,
    edition: &str,
    licence_status: &str,
) -> Result<(), QaError> {
    let expected = json!({
        "installation_id": id,
        "edition": edition,
        "licence_status": licence_status,
        "customer_ready": false,
        "lms_available": false,
        "marketplace_available": false,
        "company_premium_switch_available": false,
    });
    assert_eq!(
        db.sql_json(&format!(
            "begin;set local role anon;\n          {}\n          {CAPABILITY};commit;",
            request("/rpc/installation_capabilities", "POST"),
        ))
        .await?,
        expected
    );
    for role in ["authenticated", "service_role"] {
        assert_eq!(
            db.sql_json(&format!("set role {role}; {CAPABILITY}"))
                .await?,
            expected
        );
        let err = db
            .sql(&format!(
                "set role {role}; select * from private.installation_verified_licence"
            ))
            .await
            .expect_err("expected 42501 on installation_verified_licence");
        assert!(err.matches("42501"), "{err}");
    }
    assert_eq!(
        db.sql("select private.customer_installation_has_active_licence()")
            .await?,
        if licence_status == "active" { "t" } else { "f" }
    );
    Ok(())
}

#[tokio::test]
async fn db_installation_edition_internal() {
    if !qa::require_portal_test_mode("db_installation_edition_internal") {
        return;
    }

    with_default_test_database("internal_edition", |db| async move {
        let admin = random_uuid();
        let status = db.sql_json(&format!("set role anon; {CAPABILITY}")).await?;
        assert_eq!(status["edition"], "internal");
        assert_eq!(status["licence_status"], "not-required");
        assert_eq!(status["marketplace_available"], true);
        assert_eq!(status["company_premium_switch_available"], true);
        assert_eq!(status["lms_available"], true);
        let inst_id = status["installation_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing installation_id"))?;
        assert!(
            inst_id.len() == 36
                && inst_id
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-')),
            "invalid installation_id: {inst_id}"
        );
        assert_eq!(db.sql_json(CAPABILITY).await?, status);
        assert_eq!(
            db.sql(
                "select 'security_invoker=true' = any(reloptions)\n      from pg_class where oid = 'public.installation_capability_state'::regclass",
            )
            .await?,
            "t"
        );
        assert_eq!(
            db.sql("select private.customer_installation_has_active_licence()")
                .await?,
            "f"
        );

        // Existing installations are never automatically converted or locked down.
        db.sql(&format!(
            "insert into auth.users(id,email) values ({},'admin@example.invalid');\n    insert into public.user_roles(user_id,role) values ({},'admin');",
            q(&admin),
            q(&admin),
        ))
        .await?;
        assert_eq!(
            db.sql(&format!(
                "set role service_role;\n    select public.human_login_profile_active({})",
                q(&admin),
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.actor(
                &admin,
                &format!(
                    "{} select public.portal_access();",
                    request("/rpc/portal_access", "POST"),
                ),
            )
            .await?,
            "t"
        );
        let err = db
            .sql(&provision(&random_uuid(), "customer-managed"))
            .await
            .expect_err("expected 55000 for populated-instance conversion");
        assert!(err.matches("55000"), "{err}");
        let err = db
            .actor(&admin, &provision(&random_uuid(), "customer-self-hosted"))
            .await
            .expect_err("expected 42501 for actor provision");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(db.sql_json(CAPABILITY).await?, status);
        println!(
            "PASS existing internal installation, actor authority and populated-instance conversion denial"
        );
        Ok(())
    })
    .await
    .expect("db_installation_edition_internal failed");
}

async fn run_customer_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("customer_edition", move |db| async move {
        let edition = edition_owned.as_str();
        let id = random_uuid();
        let admin = random_uuid();
        let login_operations = ["reserve_login_attempt", "human_login_profile_active"];

        let err = db
            .sql(&provision(&id, "internal"))
            .await
            .expect_err("expected 22023 for internal provision");
        assert!(err.matches("22023"), "{err}");
        db.sql(&provision(&id, edition)).await?;
        db.sql(&provision(&id, edition)).await?;
        let err = db
            .sql(&provision(&random_uuid(), edition))
            .await
            .expect_err("expected 55000 for mismatched installation id");
        assert!(err.matches("55000"), "{err}");
        let err = db
            .sql("delete from private.installation_identity")
            .await
            .expect_err("expected 55000 on delete installation_identity");
        assert!(err.matches("55000"), "{err}");
        let err = db
            .sql("update private.installation_identity set edition='internal'")
            .await
            .expect_err("expected 55000 on update installation_identity");
        assert!(err.matches("55000"), "{err}");
        assert_capabilities(&db, &id, edition, "unlicensed").await?;
        assert_login_gate(&db, false).await?;

        let now = now_ms();
        let limits = json!({
            "seat_count": 50,
            "storage_bytes": 2_147_483_648_i64,
            "api_requests_per_minute": 60,
        });
        let terms = |issued: f64, starts: f64, expires: f64, grace: f64| -> Result<Value, QaError> {
            Ok(json!({
                "installation_id": id,
                "edition": edition,
                "release_commit": "0123456789abcdef0123456789abcdef01234567",
                "issued_at": date_offset(now, issued)?,
                "starts_at": date_offset(now, starts)?,
                "expires_at": date_offset(now, expires)?,
                "grace_until": date_offset(now, grace)?,
                "modules": ["lms"],
                "limits": limits,
            }))
        };
        let scheduled = terms(-14.0, 3.0, 8.0, 9.0)?;

        let mut bad_edition = scheduled.clone();
        bad_edition["edition"] = json!("internal");
        let mut bad_id = scheduled.clone();
        bad_id["installation_id"] = json!(random_uuid());
        let mut bad_modules = scheduled.clone();
        bad_modules["modules"] = json!(["lms", "finance"]);
        let mut bad_grace = scheduled.clone();
        bad_grace["grace_until"] = json!(date_offset(now, 40.0)?);
        let mut bad_starts = scheduled.clone();
        bad_starts["starts_at"] = json!("infinity");
        let mut bad_limits = scheduled.clone();
        bad_limits["limits"]["seat_count"] = json!(1.5);
        for invalid in [
            bad_edition,
            bad_id,
            bad_modules,
            bad_grace,
            bad_starts,
            bad_limits,
        ] {
            let err = db
                .sql(&install(&invalid))
                .await
                .expect_err("expected 22023 for invalid licence terms");
            assert!(err.matches("22023"), "{err}");
        }

        db.sql(&install(&scheduled)).await?;
        db.sql(&install(&scheduled)).await?;
        assert_capabilities(&db, &id, edition, "scheduled").await?;
        assert_login_gate(&db, false).await?;

        let active = terms(-13.0, -2.0, 2.0, 4.0)?;
        db.sql(&install(&active)).await?;
        let err = db
            .sql(&install(&scheduled))
            .await
            .expect_err("expected 40001 for stale scheduled licence");
        assert!(err.matches("40001"), "{err}");
        let mut wrong_commit = active.clone();
        wrong_commit["release_commit"] = json!("f".repeat(40));
        let err = db
            .sql(&install(&wrong_commit))
            .await
            .expect_err("expected 40001 for same-issue-time commit change");
        assert!(err.matches("40001"), "{err}");
        db.sql(&install(&active)).await?;
        assert_capabilities(&db, &id, edition, "active").await?;
        assert_login_gate(&db, false).await?;

        let configure = |release: &str, enabled: bool| {
            let db = db.clone();
            let stmt = format!(
                "select private.configure_academy_course_access({},{},{enabled})",
                q(&id),
                q(release),
            );
            async move { db.sql(&stmt).await }
        };
        let active_release = active["release_commit"]
            .as_str()
            .ok_or_else(|| QaError::new("missing active.release_commit"))?;
        configure(active_release, true).await?;
        assert_login_gate(&db, true).await?;

        let grace = terms(-12.0, -7.0, -2.0, 2.0)?;
        db.sql(&install(&grace)).await?;
        assert_capabilities(&db, &id, edition, "grace").await?;
        assert_login_gate(&db, true).await?;

        db.sql(&install(&terms(-11.0, -6.0, -4.0, -1.0)?)).await?;
        assert_capabilities(&db, &id, edition, "expired").await?;
        assert_login_gate(&db, false).await?;

        let mut renewed = terms(-6.0, -1.0, 3.0, 6.0)?;
        renewed["release_commit"] = json!("f".repeat(40));
        db.sql(&install(&renewed)).await?;
        assert_capabilities(&db, &id, edition, "active").await?;
        assert_login_gate(&db, false).await?;

        // An actor in the local administrator role cannot open any customer
        // business transport merely because the identity and licence are valid.
        db.sql(&format!(
            "insert into auth.users(id,email) values ({},'admin@example.invalid');\n      insert into public.user_roles(user_id,role) values ({},'admin');",
            q(&admin),
            q(&admin),
        ))
        .await?;
        let err = db
            .actor(&admin, &install(&terms(-1.0, -1.0, 8.0, 9.0)?))
            .await
            .expect_err("expected 42501 for actor install");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .actor(&admin, "select * from private.installation_verified_licence")
            .await
            .expect_err("expected 42501 on installation_verified_licence");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .sql("set role service_role; select * from private.installation_identity")
            .await
            .expect_err("expected 42501 on installation_identity");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .actor(
                &admin,
                "select public.accounting_settlement_journal('2020-02-01','2020-02-01')",
            )
            .await
            .expect_err("expected 42501 on accounting_settlement_journal");
        assert!(err.matches("42501"), "{err}");

        for (path, method) in [
            ("/rpc/commission_report", "POST"),
            ("/rpc/dashboard_financial_summary", "POST"),
            ("/rpc/accounting_settlement_journal", "POST"),
            ("/rpc/set_company_premium", "POST"),
            ("/rpc/company_course_webhook_subscribe", "POST"),
            ("/rpc/require_portal_access", "POST"),
            ("/rpc/course_workspace", "POST"),
            ("/rpc/installation_capabilities/", "POST"),
            ("/rpc/installation_capabilities_extra", "POST"),
            ("/rpc/installation_capabilities", "PATCH"),
            ("/installation_capability_state", "GET"),
            ("/jobs", "GET"),
        ] {
            let err = db
                .actor(&admin, &request(path, method))
                .await
                .expect_err("expected 42501 for admin request");
            assert!(err.matches("42501"), "{err}");
            let err = db
                .sql(&format!(
                    "begin;set local role anon; {} commit;",
                    request(path, method),
                ))
                .await
                .expect_err("expected 42501 for anon request");
            assert!(err.matches("42501"), "{err}");
        }
        let err = db
            .sql(&format!(
                "begin;set local role service_role;{}commit;",
                request("/rpc/commission_report", "POST"),
            ))
            .await
            .expect_err("expected 42501 for service_role commission_report");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .actor(&admin, "select public.require_portal_access()")
            .await
            .expect_err("expected 42501 for require_portal_access without path");
        assert!(err.matches("42501"), "{err}");

        for method in ["GET", "HEAD", "POST"] {
            assert_eq!(
                db.actor(
                    &admin,
                    &format!("{}select 1", request("/rpc/installation_capabilities", method)),
                )
                .await?,
                "1"
            );
        }
        assert_eq!(db.sql("select count(*) from auth.users").await?, "1");

        let renewed_release = renewed["release_commit"]
            .as_str()
            .ok_or_else(|| QaError::new("missing renewed.release_commit"))?;
        configure(renewed_release, true).await?;

        let confirmed = random_uuid();
        let suspended = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values\n      ({},'confirmed@example.invalid',now()),\n      ({},'suspended@example.invalid',now());\n      update public.profiles set active=false where id={};\n      insert into private.user_login_aliases(user_id,username) values({},'training.lead');",
            q(&confirmed),
            q(&suspended),
            q(&suspended),
            q(&confirmed),
        ))
        .await?;
        let lookup = |identity: &str| format!("select public.human_login_profile_active({})", q(identity));
        assert_eq!(
            service_request(
                &db,
                "human_login_profile_active",
                &lookup(&confirmed),
                "POST",
                &json!({}),
            )
            .await?,
            "t"
        );
        for identity in [&admin, &suspended, &random_uuid()] {
            assert_eq!(
                service_request(
                    &db,
                    "human_login_profile_active",
                    &lookup(identity),
                    "POST",
                    &json!({}),
                )
                .await?,
                "f"
            );
        }
        let statements = [
            "select public.reserve_login_attempt(repeat('f',64))".to_owned(),
            lookup(&confirmed),
        ];
        assert_eq!(
            service_request(&db, login_operations[0], &statements[0], "POST", &json!({})).await?,
            "t"
        );
        assert_eq!(
            service_request(&db, login_operations[1], &statements[1], "POST", &json!({})).await?,
            "t"
        );
        for (index, operation) in login_operations.iter().enumerate() {
            for method in ["GET", "HEAD", "PATCH"] {
                let err = service_request(&db, operation, "select 1", method, &json!({}))
                    .await
                    .expect_err("expected 42501 for disallowed method");
                assert!(err.matches("42501"), "{err}");
            }
            for name in ["accept-profile", "content-profile"] {
                let err = service_request(
                    &db,
                    operation,
                    "select 1",
                    "POST",
                    &json!({ name: "private" }),
                )
                .await
                .expect_err("expected 42501 for private profile header");
                assert!(err.matches("42501"), "{err}");
            }
            let err = db
                .actor(&admin, &request(&format!("/rpc/{operation}"), "POST"))
                .await
                .expect_err("expected 42501 for actor calling service login op");
            assert!(err.matches("42501"), "{err}");
            for role in ["anon", "authenticated"] {
                let err = db
                    .sql(&format!("set role {role}; {}", statements[index]))
                    .await
                    .expect_err("expected 42501 for direct role call");
                assert!(err.matches("42501"), "{err}");
            }
        }
        let err = service_request(
            &db,
            "human_login_profile_active/",
            "select 1",
            "POST",
            &json!({}),
        )
        .await
        .expect_err("expected 42501 for trailing slash");
        assert!(err.matches("42501"), "{err}");
        let err = service_request(&db, "course_workspace", "select 1", "POST", &json!({}))
            .await
            .expect_err("expected 42501 for course_workspace");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .sql(&format!(
                "begin;set local role service_role;\n      {} select 1;commit;",
                request("/profiles", "GET"),
            ))
            .await
            .expect_err("expected 42501 for service_role /profiles");
        assert!(err.matches("42501"), "{err}");

        configure(renewed_release, false).await?;
        assert_login_gate(&db, false).await?;
        println!(
            "PASS {edition} pins its identity, checks bound licence transitions and permits only the scoped service login transport"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_installation_edition_customer_self_hosted() {
    if !qa::require_portal_test_mode("db_installation_edition_customer_self_hosted") {
        return;
    }
    run_customer_edition("customer-self-hosted")
        .await
        .expect("db_installation_edition_customer_self_hosted failed");
}

#[tokio::test]
async fn db_installation_edition_customer_managed() {
    if !qa::require_portal_test_mode("db_installation_edition_customer_managed") {
        return;
    }
    run_customer_edition("customer-managed")
        .await
        .expect("db_installation_edition_customer_managed failed");
}
