//! Ported from `scripts/academy-first-administrator-db-tests.mjs`.
//! Exercises the offline signed first-admin flow and its durable one-time receipt.

use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa::{
    self, QaError,
    academy::{
        AcademyCourseAccessOptions, AcademyCourseAccessReceipt, AcademyExpected, AcademyKeyPair,
        AcademyStatusOptions, MigrationLedgerReceipt, PrepareAcademyOptions,
        configure_academy_course_access, prepare_academy_installation,
        read_academy_installation_status, sign_academy_licence, synthetic_academy_fixture,
    },
    db::{q, with_default_test_database},
    util::random_uuid,
};

fn bootstrap(installation: &str, release: &str, administrator: &str) -> String {
    format!(
        "select private.bootstrap_academy_first_administrator({},{},{})",
        q(installation),
        q(release),
        q(administrator)
    )
}

fn parse_iso_ms(raw: &str) -> Result<i64, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .map_err(|err| QaError::new(format!("Invalid timestamp '{raw}': {err}")))?;
    Ok((dt.unix_timestamp_nanos() / 1_000_000) as i64)
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_first_admin", move |db| async move {
        let edition = edition_owned.as_str();
        let release = "a5".repeat(20);
        let (terms, keypair, envelope, now) = synthetic_academy_fixture(edition, &release)?;
        let expected = AcademyExpected::from(&terms);
        let installation = terms.installation_id.clone();

        let first = random_uuid();
        let other = random_uuid();
        let unconfirmed = random_uuid();
        let suspended = random_uuid();
        let participant = random_uuid();

        let select_admin = |administrator: &str| bootstrap(&installation, &release, administrator);
        let base_prepare = PrepareAcademyOptions {
            envelope: envelope.clone(),
            public_key: keypair.verifying_key,
            expected: expected.clone(),
            now_ms: Some(now),
            first_administrator: None,
            release_pdf_brand: None,
        };
        let prepare_admin = |administrator: &str| {
            let mut opts = base_prepare.clone();
            opts.first_administrator = Some(administrator.to_owned());
            let db = db.clone();
            async move { prepare_academy_installation(&db, &opts).await }
        };
        let base_status = AcademyStatusOptions {
            envelope: envelope.clone(),
            public_key: keypair.verifying_key,
            expected: expected.clone(),
            now_ms: Some(now),
            require_exact_licence: false,
            operational_inventory: false,
        };

        // The internal database and the as-yet unlicensed dedicated edition cannot grant a role.
        let err = db
            .sql(&select_admin(&first))
            .await
            .expect_err("internal db cannot bootstrap first admin");
        assert!(err.matches("55000"), "expected 55000, got: {err}");

        let err = read_academy_installation_status(&db, &base_status)
            .await
            .expect_err("unprovisioned status must fail");
        assert!(
            err.matches("academy_status_target_mismatch"),
            "expected academy_status_target_mismatch, got: {err}"
        );

        db.sql(&format!(
            "select private.provision_customer_installation({},{})",
            q(&installation),
            q(edition)
        ))
        .await?;

        let err = db
            .sql(&select_admin(&first))
            .await
            .expect_err("unlicensed db cannot bootstrap first admin");
        assert!(err.matches("55000"), "expected 55000, got: {err}");

        prepare_academy_installation(&db, &base_prepare).await?;

        let err = db
            .sql(&select_admin(&first))
            .await
            .expect_err("unknown user cannot bootstrap first admin");
        assert!(err.matches("55000"), "expected 55000, got: {err}");

        // Exact signed profile switches are reversible, and a stale closure only
        // affects its own release. A cross-edition signature cannot mutate it.
        let base_access = AcademyCourseAccessOptions {
            envelope: envelope.clone(),
            public_key: keypair.verifying_key,
            expected: expected.clone(),
            now_ms: Some(now),
            enabled: true,
            release_pdf_brand: None,
        };
        let expected_access = AcademyCourseAccessReceipt {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: release.clone(),
            enabled: true,
        };

        assert_eq!(
            configure_academy_course_access(&db, &base_access).await?,
            expected_access
        );
        assert_eq!(
            read_academy_installation_status(&db, &base_status)
                .await?
                .course_access_status,
            Some("active".to_owned())
        );

        db.sql(
            "\n      create schema if not exists supabase_migrations;\n      create table if not exists supabase_migrations.schema_migrations (version text primary key);\n      insert into supabase_migrations.schema_migrations(version) values ('20700101000001');\n    ",
        )
        .await?;

        let inventory = read_academy_installation_status(&db, &base_status).await?;
        assert_eq!(inventory.installation_id, installation);
        assert_eq!(inventory.edition, edition);
        assert_eq!(inventory.release_commit, release);
        assert_eq!(inventory.licence_status, "active");
        assert_eq!(inventory.course_access_status, Some("active".to_owned()));
        assert_eq!(
            inventory.migration_ledger,
            Some(MigrationLedgerReceipt {
                count: 1,
                last_version: Some("20700101000001".to_owned()),
                sha256: None,
            })
        );
        assert_eq!(inventory.quota_usage, None);
        assert_eq!(
            parse_iso_ms(&inventory.licence_expires_at)?,
            parse_iso_ms(&terms.expires_at)?
        );
        assert_eq!(
            parse_iso_ms(&inventory.licence_grace_until)?,
            parse_iso_ms(&terms.grace_until)?
        );

        let mut alternate_terms = terms.clone();
        alternate_terms.edition = if edition == "customer-managed" {
            "customer-self-hosted".to_owned()
        } else {
            "customer-managed".to_owned()
        };
        let alternate_key = AcademyKeyPair::generate()?;
        let alternate_access = AcademyCourseAccessOptions {
            envelope: sign_academy_licence(&alternate_terms, &alternate_key.signing_key)?,
            public_key: alternate_key.verifying_key,
            expected: AcademyExpected::from(&alternate_terms),
            now_ms: Some(now),
            enabled: false,
            release_pdf_brand: None,
        };
        let err = configure_academy_course_access(&db, &alternate_access)
            .await
            .expect_err("cross-edition signature must fail");
        assert!(
            err.matches("confirmation_failed"),
            "expected confirmation_failed, got: {err}"
        );
        assert_eq!(
            db.sql("select release_commit from private.academy_course_access")
                .await?,
            release
        );

        let expired_now = parse_iso_ms(&terms.grace_until)?;
        let expired_enable = AcademyCourseAccessOptions {
            now_ms: Some(expired_now),
            enabled: true,
            ..base_access.clone()
        };
        let err = configure_academy_course_access(&db, &expired_enable)
            .await
            .expect_err("expired licence cannot enable course access");
        assert!(
            err.matches("licence_is_not_active"),
            "expected licence_is_not_active, got: {err}"
        );

        let expired_disable = AcademyCourseAccessOptions {
            now_ms: Some(expired_now),
            enabled: false,
            ..base_access.clone()
        };
        let expected_disabled = AcademyCourseAccessReceipt {
            enabled: false,
            ..expected_access.clone()
        };
        assert_eq!(
            configure_academy_course_access(&db, &expired_disable).await?,
            expected_disabled
        );
        let expired_status = AcademyStatusOptions {
            now_ms: Some(expired_now),
            ..base_status.clone()
        };
        assert_eq!(
            read_academy_installation_status(&db, &expired_status)
                .await?
                .course_access_status,
            None
        );
        assert_eq!(
            configure_academy_course_access(&db, &expired_disable).await?,
            expected_disabled
        );

        let user_rows = [&first, &other, &unconfirmed, &suspended, &participant]
            .into_iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                let confirmed = if id == &unconfirmed { "null" } else { "now()" };
                format!("({},{},{confirmed})", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "\n      insert into auth.users(id,email,email_confirmed_at) values\n        {user_rows};\n      update public.profiles set active = false where id = {};\n      insert into public.user_roles(user_id,role) values ({}, 'participant');\n    ",
            q(&suspended),
            q(&participant),
        ))
        .await?;

        let err = db
            .sql(&bootstrap(&random_uuid(), &release, &first))
            .await
            .expect_err("wrong installation id must fail");
        assert!(err.matches("55000"), "expected 55000, got: {err}");

        let err = db
            .sql(&bootstrap(&installation, &"c9".repeat(20), &first))
            .await
            .expect_err("wrong release commit must fail");
        assert!(err.matches("55000"), "expected 55000, got: {err}");

        for id in [&unconfirmed, &suspended, &participant] {
            let err = prepare_admin(id)
                .await
                .expect_err("ineligible user cannot become first admin");
            assert!(err.matches("roles"), "expected roles error, got: {err}");
        }

        let err = db
            .actor(&first, &select_admin(&first))
            .await
            .expect_err("authenticated actor cannot call bootstrap");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        for role in ["anon", "service_role"] {
            let err = db
                .sql(&format!(
                    "begin; set local role {role}; {}; commit;",
                    select_admin(&first)
                ))
                .await
                .expect_err("non-postgres role cannot call bootstrap");
            assert!(err.matches("42501"), "expected 42501, got: {err}");
        }

        let err = db
            .actor(&first, "select * from private.academy_first_administrator")
            .await
            .expect_err("authenticated cannot read private.academy_first_administrator");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        db.sql(&format!(
            "insert into public.user_roles(user_id, role) values ({}, 'admin')",
            q(&other)
        ))
        .await?;
        let err = prepare_admin(&first)
            .await
            .expect_err("existing admin blocks first-admin bootstrap");
        assert!(err.matches("55000"), "expected 55000, got: {err}");
        db.sql(&format!(
            "delete from public.user_roles where user_id = {}",
            q(&other)
        ))
        .await?;

        // Two operators can race. There is still exactly one administrator and receipt.
        let (res_first, res_other) = tokio::join!(prepare_admin(&first), prepare_admin(&other));
        let mut confirmed = Vec::new();
        let mut rejected_count = 0_usize;
        for res in [res_first, res_other] {
            match res {
                Ok(val) => confirmed.push(val),
                Err(_) => rejected_count += 1,
            }
        }
        assert_eq!(confirmed.len(), 1);
        assert_eq!(rejected_count, 1);

        let result = confirmed.into_iter().next().expect("confirmed len == 1");
        let winner = result
            .first_administrator
            .clone()
            .ok_or_else(|| QaError::new("missing first_administrator"))?;
        let loser = if winner == first { &other } else { &first };
        assert!(winner == first || winner == other);
        assert!(!result.customer_ready);
        assert_eq!(prepare_admin(&winner).await?, result);

        let err = prepare_admin(loser)
            .await
            .expect_err("loser cannot overwrite first admin");
        assert!(err.matches("55000"), "expected 55000, got: {err}");

        assert_eq!(
            db.sql("select user_id from public.user_roles where role='admin'")
                .await?,
            winner
        );
        assert_eq!(
            db.sql("select administrator_id from private.academy_first_administrator")
                .await?,
            winner
        );

        // Later suspension or directory deletion does not restore the bootstrap entry point.
        db.sql(&format!(
            "update public.profiles set active = false where id = {}",
            q(&winner)
        ))
        .await?;
        let err = prepare_admin(&winner)
            .await
            .expect_err("suspended winner cannot re-bootstrap");
        assert!(err.matches("55000"), "expected 55000, got: {err}");

        db.sql(&format!("delete from auth.users where id = {}", q(&winner)))
            .await?;
        let err = prepare_admin(loser)
            .await
            .expect_err("deleted winner does not reopen bootstrap");
        assert!(err.matches("55000"), "expected 55000, got: {err}");
        assert_eq!(
            db.sql("select administrator_id from private.academy_first_administrator")
                .await?,
            winner
        );

        println!(
            "PASS {edition}: signed first-admin preparation, concurrent operators, receipts and role isolation"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_first_administrator_managed() {
    if !qa::require_portal_test_mode("db_academy_first_administrator_managed") {
        return;
    }
    run_edition("customer-managed")
        .await
        .expect("db_academy_first_administrator_managed failed");
}

#[tokio::test]
async fn db_academy_first_administrator_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_first_administrator_self_hosted") {
        return;
    }
    run_edition("customer-self-hosted")
        .await
        .expect("db_academy_first_administrator_self_hosted failed");
}
