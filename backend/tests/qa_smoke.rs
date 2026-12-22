//! Smoke tests for the shared Rust QA harness (`backend/tests/qa/`),
//! containing offline harness self-checks plus two ported integration tests:
//! - `db_company_lms_activation` (ported from `scripts/company-lms-activation-db-tests.mjs`)
//! - `api_welcome_progress` (ported from `scripts/welcome-api-check.mjs`)
//!
//! Integration tests are `#[ignore]`-free and skip cleanly unless
//! `PORTAL_TEST_MODE=1` is set.
#![cfg(feature = "finance-db")]

pub mod qa;

use serde_json::{Value, json};

#[test]
fn harness_quote_sql_pdf_and_utf8_stream() {
    assert_eq!(qa::db::quote_sql("O'Reilly"), "'O''Reilly'");
    assert_eq!(qa::db::q("plain"), "'plain'");

    let pdf = qa::util::accounting_test_pdf(Some("Test (1)\\2"));
    let pdf_text = String::from_utf8_lossy(&pdf);
    assert!(pdf_text.starts_with("%PDF-1.4\n"));
    assert!(pdf_text.contains(r"Test \(1\)\\2"));
    assert!(pdf_text.ends_with("%%EOF\n"));

    let mut collector = qa::util::Utf8StreamCollector::new();
    let sample = "Grüße € 🚀".as_bytes();
    for chunk in sample.chunks(2) {
        collector.push(chunk);
    }
    assert_eq!(collector.finish(), "Grüße € 🚀");
}

#[test]
fn harness_migration_archive_loads() {
    let names = qa::util::migration_names().expect("migration archive must decode");
    assert!(names.len() >= 784, "expected packed migration prefix");
    let first = qa::util::read_migration_text(names[0]).expect("first migration readable");
    assert!(!first.trim().is_empty());

    let academy_migrations = qa::academy::load_academy_migrations().expect("academy migrations");
    let inventory =
        qa::academy::academy_migration_inventory(&academy_migrations).expect("inventory digest");
    assert_eq!(inventory.count, academy_migrations.len());
    assert_eq!(inventory.sha256.len(), 64);
}

#[test]
fn harness_academy_ed25519_sign_and_verify() {
    let release = "a5".repeat(20);
    let (terms, keypair, envelope, now) =
        qa::academy::synthetic_academy_fixture("customer-self-hosted", &release)
            .expect("synthetic academy fixture");
    let expected = qa::academy::AcademyExpected::from(&terms);

    let verified = qa::academy::verify_academy_licence(
        &envelope,
        &keypair.verifying_key,
        &expected,
        Some(now),
    )
    .expect("valid licence must verify");
    assert_eq!(verified.state, "active");
    assert_eq!(verified.terms, terms);

    let pem = keypair.public_key_pem().expect("public PEM");
    let parsed_vk = qa::academy::verifying_key_from_pem(&pem).expect("parse public PEM");
    assert_eq!(parsed_vk, keypair.verifying_key);

    let wrong_expected = qa::academy::AcademyExpected {
        edition: "customer-managed".to_owned(),
        ..expected.clone()
    };
    assert!(
        qa::academy::verify_academy_licence(&envelope, &parsed_vk, &wrong_expected, Some(now))
            .is_err()
    );

    let mut renewed_terms = terms.clone();
    renewed_terms.issued_at = qa::academy::format_utc_millis(now - 3 * 86_400_000).expect("ts");
    let renewed_envelope = qa::academy::sign_academy_licence(&renewed_terms, &keypair.signing_key)
        .expect("renew sign");
    let renewal = qa::academy::verify_academy_licence_renewal(
        &envelope,
        &renewed_envelope,
        &parsed_vk,
        &expected,
        Some(now),
    )
    .expect("renewal must verify");
    assert_eq!(renewal.state, "active");
    assert_eq!(renewal.previous, terms);
    assert_eq!(renewal.terms, renewed_terms);
}

#[test]
fn harness_openapi_and_zod_contract_validators() {
    let portal = qa::contracts::ContractValidator::portal();
    let academy = qa::contracts::ContractValidator::academy();
    let accounts = qa::contracts::ContractValidator::accounts();
    assert!(portal.paths().expect("portal paths").len() > 50);
    assert!(academy.paths().expect("academy paths").len() > 30);
    assert!(accounts.paths().expect("accounts paths").len() >= 10);

    let id = qa::util::random_uuid();
    qa::contracts::assert_zod_schema(
        "academyBrandingSettings",
        &json!({
            "installation_id": id,
            "version": 1,
            "name": "Fictional Lernakademie",
            "short_name": "Lernakademie",
            "theme_color": "#21b097",
        }),
    )
    .expect("valid branding passes");

    assert!(
        qa::contracts::assert_zod_schema(
            "academyBrandingSettings",
            &json!({
                "installation_id": id,
                "version": 1,
                "name": "<b>XSS</b>",
                "short_name": "XSS",
                "theme_color": "#21b097",
            }),
        )
        .is_err()
    );

    qa::contracts::assert_zod_schema(
        "courseWithdrawalWindowSchema",
        &json!({
            "deadline_at": "2026-12-20T12:00:00Z",
            "can_withdraw": true,
        }),
    )
    .expect("withdrawal window passes");

    qa::contracts::verify_account_http_response(
        "deletions/access",
        "GET",
        200,
        &json!({ "can_admin": true, "kinds": ["job"] }),
    )
    .expect("accounts contract passes");

    qa::contracts::rpc_request(
        "request_company_participant_link",
        &json!({
            "p_organisation_id": id,
            "p_luminovia_user_id": "LV-0000-1111-2222-3333-4444",
            "p_request_id": id,
        }),
    )
    .expect("rpc request passes");

    qa::contracts::assert_lms_response(
        "request_company_participant_link",
        &json!({ "status": "request_submitted" }),
    )
    .expect("lms response passes");

    // Verify lookahead and Unicode property regexes extracted from contracts.
    assert!(qa::contracts::ecma_regex_matches(
        r"^(?=.*[A-Z])(?=.*[a-z])(?=.*[0-9])(?=.*[!@#$%^&*()_+\-=[\]{}|;:,.<>?/])[^\x00-\x1f\x7f]+$",
        "ValidPass1!",
    )
    .unwrap());
    assert!(!qa::contracts::ecma_regex_matches(
        r"^(?=.*[A-Z])(?=.*[a-z])(?=.*[0-9])(?=.*[!@#$%^&*()_+\-=[\]{}|;:,.<>?/])[^\x00-\x1f\x7f]+$",
        "weakpass",
    )
    .unwrap());
    assert!(qa::contracts::ecma_regex_matches(r"^\/(?!\/)[^\\\x00-\x20\x7f]*$", "/inbox").unwrap());
    assert!(
        !qa::contracts::ecma_regex_matches(r"^\/(?!\/)[^\\\x00-\x20\x7f]*$", "//evil.example")
            .unwrap()
    );
}

/// Ported from `scripts/company-lms-activation-db-tests.mjs`.
/// Verifies delegated activation independently from entitlement and retained Standard access.
#[tokio::test]
async fn db_company_lms_activation() {
    if !qa::require_portal_test_mode("db_company_lms_activation") {
        return;
    }

    qa::db::with_default_test_database("company_lms_activation", |db| async move {
        let org = qa::util::random_uuid();
        let other = qa::util::random_uuid();
        let admin = qa::util::random_uuid();
        let management = qa::util::random_uuid();
        let client = qa::util::random_uuid();
        let participant = qa::util::random_uuid();

        for (id, role) in [
            (&admin, "admin"),
            (&management, "management"),
            (&client, "client"),
            (&participant, "participant"),
        ] {
            let email = format!("{id}@example.invalid");
            db.sql(&format!(
                "insert into auth.users(id,email) values ({},{});\
                 insert into public.user_roles(user_id,role) values ({},{})",
                qa::db::q(id),
                qa::db::q(&email),
                qa::db::q(id),
                qa::db::q(role),
            ))
            .await?;
        }
        db.sql(&format!(
            "insert into public.organisations(id,name) values ({},'Example training'),({},'Other company');\
             insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{})",
            qa::db::q(&org),
            qa::db::q(&other),
            qa::db::q(&client),
            qa::db::q(&org),
        ))
        .await?;

        let read = {
            let db = db.clone();
            move |who: String, org_id: String| {
                let db = db.clone();
                async move {
                    db.actor_json(
                        &who,
                        &format!("select public.company_lms_activation({})", qa::db::q(&org_id)),
                    )
                    .await
                }
            }
        };
        let set = {
            let db = db.clone();
            move |who: String, field: &'static str, enabled: bool, version: i64, org_id: String| {
                let db = db.clone();
                async move {
                    db.actor_json(
                        &who,
                        &format!(
                            "select public.set_company_lms_activation({},{},{enabled},{version})",
                            qa::db::q(&org_id),
                            qa::db::q(field),
                        ),
                    )
                    .await
                }
            }
        };

        assert_eq!(
            read(client.clone(), org.clone()).await?,
            json!({
                "entitled": false,
                "active": false,
                "delegated": false,
                "can_delegate": false,
                "version": 0,
            })
        );

        for denied in [
            read(client.clone(), other.clone()).await,
            read(participant.clone(), org.clone()).await,
            set(client.clone(), "delegation", true, 0, org.clone()).await,
            set(client.clone(), "activation", true, 0, other.clone()).await,
        ] {
            let err = denied.expect_err("expected 42501 denial");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        let v1 = set(management.clone(), "delegation", true, 0, org.clone()).await?;
        assert_eq!(v1["version"], 1);

        let err = set(client.clone(), "activation", true, 1, org.clone())
            .await
            .expect_err("expected 42501 before entitlement");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let req_id = qa::util::random_uuid();
        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium({},true,1,{})",
                qa::db::q(&org),
                qa::db::q(&req_id),
            ),
        )
        .await?;

        assert_eq!(read(client.clone(), org.clone()).await?["active"], true);
        assert_eq!(
            set(client.clone(), "activation", false, 2, org.clone()).await?["active"],
            false
        );
        assert_eq!(
            db.sql(&format!(
                "select private.company_premium_enabled({})",
                qa::db::q(&org)
            ))
            .await?,
            "f"
        );

        let err = set(client.clone(), "activation", true, 2, org.clone())
            .await
            .expect_err("expected 40001 stale version");
        assert!(err.matches("40001"), "expected 40001, got {err}");

        assert_eq!(
            set(client.clone(), "activation", true, 3, org.clone()).await?["active"],
            true
        );
        assert_eq!(
            db.sql(&format!(
                "select private.company_premium_enabled({})",
                qa::db::q(&org)
            ))
            .await?,
            "t"
        );

        set(admin.clone(), "delegation", false, 4, org.clone()).await?;
        let err = set(client.clone(), "activation", false, 5, org.clone())
            .await
            .expect_err("expected 42501 after delegation revoked");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        assert_eq!(
            set(management.clone(), "activation", false, 5, org.clone()).await?["entitled"],
            true
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where actor_id={} and action='company.lms_activation' and resource_id={}",
                qa::db::q(&client),
                qa::db::q(&org),
            ))
            .await?,
            "2"
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            qa::db::q(&client)
        ))
        .await?;
        let err = read(client.clone(), org.clone())
            .await
            .expect_err("expected 42501 after membership removal");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        db.sql(&format!(
            "update public.organisations set archived_at=now() where id={}",
            qa::db::q(&org)
        ))
        .await?;
        let err = set(admin.clone(), "activation", true, 6, org.clone())
            .await
            .expect_err("expected 42501 after org archive");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        println!("PASS company LMS grants, self-service, scope, revision, archive, removal and audit");
        Ok(())
    })
    .await
    .expect("db_company_lms_activation failed");
}

/// Ported from `scripts/welcome-api-check.mjs`.
/// Verifies actual Auth/REST welcome progress persistence, peer/admin isolation,
/// optimistic locking, forged argument rejection, and suspended-session denial.
#[tokio::test]
async fn api_welcome_progress() {
    if !qa::require_portal_test_mode("api_welcome_progress") {
        return;
    }

    qa::api::with_api_fixture(|fixture| async move {
        let first = fixture.actor("welcome-first", "lecturer").await?;
        let peer = fixture.actor("welcome-peer", "lecturer").await?;
        let admin = fixture.actor("welcome-admin", "admin").await?;

        let read = |who: &qa::api::TestActor| {
            let client = who.client.clone();
            async move {
                qa::api::checked(
                    client.rpc_empty("get_welcome_progress").await?,
                    "read welcome progress",
                )
            }
        };
        let save = |who: &qa::api::TestActor, step: &str, status: &str, version: i64| {
            let client = who.client.clone();
            let args = json!({
                "p_step": step,
                "p_status": status,
                "p_expected_version": version,
            });
            async move { client.rpc("save_welcome_progress", args).await }
        };

        assert_eq!(
            read(&first).await?,
            json!({ "step": "welcome", "status": "active", "version": 0 })
        );
        assert_eq!(
            qa::api::checked(
                save(&first, "profile", "active", 0).await?,
                "save welcome profile step"
            )?,
            json!({ "step": "profile", "status": "active", "version": 1 })
        );

        let invalid = save(&first, "security", "paused", 1).await?;
        assert_eq!(invalid.error_code(), Some("22023"));

        assert_eq!(
            read(&first).await?,
            json!({ "step": "profile", "status": "active", "version": 1 })
        );
        assert_eq!(
            read(&peer).await?,
            json!({ "step": "welcome", "status": "active", "version": 0 })
        );
        assert_eq!(
            read(&admin).await?,
            json!({ "step": "welcome", "status": "active", "version": 0 })
        );

        let stale = save(&first, "files", "active", 0).await?;
        assert_eq!(stale.error_code(), Some("PT409"));

        let forged: qa::api::ApiResponse<Value> = first
            .client
            .rpc(
                "save_welcome_progress",
                json!({
                    "p_step": "files",
                    "p_status": "active",
                    "p_expected_version": 1,
                    "p_user_id": peer.id,
                }),
            )
            .await?;
        assert!(forged.error.is_some());

        for who in [&peer, &admin] {
            let direct = who
                .client
                .from("welcome_progress")
                .select("*")
                .execute()
                .await?;
            assert!(direct.error.is_some());
        }

        qa::api::checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &first.id)
                .execute()
                .await?,
            "suspend first welcome actor",
        )?;

        assert_eq!(
            first
                .client
                .rpc_empty("get_welcome_progress")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            save(&first, "finish", "completed", 1).await?.error_code(),
            Some("42501")
        );

        println!("PASS Actual Auth/REST welcome progress persists, isolates peers/admin, rejects stale/forged/direct access and blocks suspended sessions.");
        Ok(())
    })
    .await
    .expect("api_welcome_progress failed");
}
