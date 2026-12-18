//! Ported from `scripts/academy-personal-settings-db-tests.mjs`.
//! Dedicated own-account settings, roles and licence boundary on fresh replay.

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    academy::{
        AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
        PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
        prepare_academy_installation, sign_academy_licence,
    },
    contracts::ContractValidator,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

async fn call_rpc(
    db: &TestDatabase,
    user_id: &str,
    name: &str,
    args: &[String],
) -> Result<Value, QaError> {
    let stmt = format!(
        "\n        set local request.path={};\n        set local request.method='POST';\n        select public.require_portal_access();\n        select to_json(public.{name}({}));",
        q(&format!("/rpc/{name}")),
        args.join(","),
    );
    let result = db.actor_json(user_id, &stmt).await?;
    if matches!(
        name,
        "academy_personal_settings" | "academy_save_display_name" | "academy_save_appearance"
    ) {
        ContractValidator::academy().validate_path_response(
            &format!("/rest/v1/rpc/{name}"),
            "post",
            200,
            &result,
        )?;
    }
    Ok(result)
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_personal_settings", move |db| async move {
        let edition = edition_owned.as_str();
        let learner = random_uuid();
        let teacher = random_uuid();
        let admin = random_uuid();
        let guest = random_uuid();
        let inactive = random_uuid();
        let unconfirmed = random_uuid();

        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "ac".repeat(20),
            issued_at: date_offset(now, -2.0)?,
            starts_at: date_offset(now, -1.0)?,
            expires_at: date_offset(now, 10.0)?,
            grace_until: date_offset(now, 15.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 30,
                storage_bytes: 20_000_000,
                api_requests_per_minute: 60,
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

        let user_rows = [&learner, &teacher, &admin, &guest, &inactive, &unconfirmed]
            .into_iter()
            .map(|id| {
                let confirmed = if id == &unconfirmed { "null" } else { "now()" };
                format!(
                    "({},{},{confirmed})",
                    q(id),
                    q(&format!("{id}@example.invalid"))
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "\n      insert into auth.users(id,email,email_confirmed_at) values\n        {user_rows};\n      insert into public.user_roles(user_id,role) values\n        ({},'participant'),({},'lecturer'),({},'admin'),({},'guest'),({},'lecturer'),({},'lecturer');\n      update public.profiles set active=false where id={};\n      update public.profiles set locale='en' where id={};\n      insert into private.account_ui_preferences(user_id,theme,sidebar_collapsed,version) values ({},'dark',true,7);",
            q(&learner),
            q(&teacher),
            q(&admin),
            q(&guest),
            q(&inactive),
            q(&unconfirmed),
            q(&inactive),
            q(&teacher),
            q(&teacher),
        ))
        .await?;

        let read = |id: &str| {
            let db = &db;
            let id = id.to_owned();
            async move { call_rpc(db, &id, "academy_personal_settings", &[]).await }
        };
        let save_name = |id: &str, name: &str| {
            let db = &db;
            let id = id.to_owned();
            let args = [q(name)];
            async move { call_rpc(db, &id, "academy_save_display_name", &args).await }
        };
        let appearance = |id: &str, patch: Value| {
            let db = &db;
            let id = id.to_owned();
            let args = [q(&patch.to_string())];
            async move { call_rpc(db, &id, "academy_save_appearance", &args).await }
        };

        let learner_display_name = db
            .sql(&format!(
                "select display_name from public.profiles where id={}",
                q(&learner)
            ))
            .await?;
        assert_eq!(
            read(&learner).await?,
            json!({
                "display_name": learner_display_name,
                "appearance": { "language": "en", "theme": "system", "version": 0 },
            })
        );
        assert_eq!(
            read(&teacher).await?["appearance"],
            json!({
                "language": "en",
                "theme": "dark",
                "version": 7,
            })
        );

        let admin_name = read(&admin).await?["display_name"].clone();
        assert_eq!(
            save_name(&learner, "  Classroom Learner  ").await?,
            json!("Classroom Learner")
        );
        assert_eq!(
            read(&learner).await?["display_name"],
            json!("Classroom Learner")
        );
        assert_eq!(read(&admin).await?["display_name"], admin_name);

        let err = save_name(&learner, " ")
            .await
            .expect_err("blank display name must fail 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            appearance(&learner, json!({ "language": "de", "theme": "light" })).await?,
            json!({
                "language": "de",
                "theme": "light",
                "version": 1,
            })
        );
        assert_eq!(
            appearance(&learner, json!({ "theme": "dark" })).await?,
            json!({
                "language": "de",
                "theme": "dark",
                "version": 2,
            })
        );

        for patch in [
            json!({}),
            json!({ "user_id": teacher }),
            json!({ "sidebar_collapsed": false }),
            json!({ "language": "en-GB" }),
        ] {
            let err = appearance(&learner, patch)
                .await
                .expect_err("invalid appearance patch must fail 22023");
            assert!(err.matches("22023"), "{err}");
        }

        assert_eq!(
            db.sql(&format!(
                "select sidebar_collapsed from private.account_ui_preferences where user_id={}",
                q(&teacher)
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(&format!(
                "select locale from public.profiles where id={}",
                q(&learner)
            ))
            .await?,
            "de"
        );
        assert_eq!(
            db.sql("select to_regprocedure('public.account_username()') is null")
                .await?,
            "t"
        );
        assert_eq!(
            db.sql("select to_regprocedure('public.academy_save_username(text,integer)') is null")
                .await?,
            "t"
        );

        for id in [&guest, &inactive, &unconfirmed] {
            for res in [
                read(id).await,
                save_name(id, "Must deny").await,
                appearance(id, json!({ "theme": "light" })).await,
            ] {
                let err = res.expect_err("expected 42501 for ineligible account");
                assert!(err.matches("42501"), "{err}");
            }
        }

        for name in ["account_me", "ui_preferences"] {
            let err = call_rpc(&db, &admin, name, &[])
                .await
                .expect_err("expected 42501 for removed alias rpc");
            assert!(err.matches("42501"), "{err}");
        }

        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.academy_personal_settings()','execute')"
            )
            .await?,
            "f"
        );

        let grace = AcademyTerms {
            issued_at: date_offset(now, -1.9)?,
            starts_at: date_offset(now, -1.8)?,
            expires_at: date_offset(now, -0.5)?,
            grace_until: date_offset(now, 2.0)?,
            ..terms.clone()
        };
        let grace_json = serde_json::to_string(&grace)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&grace_json)
        ))
        .await?;

        assert_eq!(
            read(&learner).await?["appearance"],
            json!({
                "language": "de",
                "theme": "dark",
                "version": 2,
            })
        );
        let err = save_name(&learner, "Grace refused")
            .await
            .expect_err("expected 42501 during grace write");
        assert!(err.matches("42501"), "{err}");
        let err = appearance(&learner, json!({ "theme": "system" }))
            .await
            .expect_err("expected 42501 during grace write");
        assert!(err.matches("42501"), "{err}");

        configure_academy_course_access(
            &db,
            &AcademyCourseAccessOptions {
                envelope,
                public_key: key.verifying_key,
                expected,
                now_ms: Some(now),
                enabled: false,
                release_pdf_brand: None,
            },
        )
        .await?;
        let err = read(&learner)
            .await
            .expect_err("expected 42501 after course access disabled");
        assert!(err.matches("42501"), "{err}");

        println!(
            "PASS {edition} exact own settings, display name and appearance, legacy retention, private scope, read-only grace, profile closure and removed alias endpoints"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_personal_settings_customer_managed() {
    if !qa::require_portal_test_mode("db_academy_personal_settings_customer_managed") {
        return;
    }
    run_edition("customer-managed")
        .await
        .expect("db_academy_personal_settings_customer_managed failed");
}

#[tokio::test]
async fn db_academy_personal_settings_customer_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_personal_settings_customer_self_hosted") {
        return;
    }
    run_edition("customer-self-hosted")
        .await
        .expect("db_academy_personal_settings_customer_self_hosted failed");
}
