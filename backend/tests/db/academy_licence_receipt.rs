//! Ported from `scripts/academy-licence-receipt-db-tests.mjs`.
//! Administrative licence receipts use the same accounting as the dedicated allocator.

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, renew_academy_installation_licence, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

fn parse_iso_ms(raw: &str) -> Result<i64, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|err| QaError::new(format!("Invalid RFC3339 timestamp '{raw}': {err}")))?;
    Ok((dt.unix_timestamp_nanos() / 1_000_000) as i64)
}

async fn as_rpc(
    db: &TestDatabase,
    id: &str,
    name: &str,
    args: &str,
    method: &str,
    profile: &str,
) -> Result<String, QaError> {
    let headers = json!({ "accept-profile": profile }).to_string();
    db.actor(
        id,
        &format!(
            "set local request.path={};\n        set local request.method={};\n        set local request.headers={};\n        select public.require_portal_access();\n        select public.{name}({args});",
            q(&format!("/rpc/{name}")),
            q(method),
            q(&headers),
        ),
    )
    .await
}

async fn read_receipt(db: &TestDatabase, id: &str) -> Result<Value, QaError> {
    let raw = as_rpc(db, id, "academy_licence_receipt", "", "POST", "public").await?;
    let val: Value = serde_json::from_str(&raw)?;
    ContractValidator::academy().validate_rpc_response("academy_licence_receipt", 200, &val)?;
    Ok(val)
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_licence_receipt", move |db| async move {
        let edition = edition_owned.as_str();
        let admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let learner = random_uuid();
        let guest = random_uuid();
        let inactive = random_uuid();
        let unconfirmed = random_uuid();
        let outsider = random_uuid();

        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "7a".repeat(20),
            issued_at: date_offset(now, -2.0)?,
            starts_at: date_offset(now, -1.0)?,
            expires_at: date_offset(now, 10.0)?,
            grace_until: date_offset(now, 15.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 12,
                storage_bytes: 1_000,
                api_requests_per_minute: 75,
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
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n      values({},'first-admin@example.invalid',now())",
            q(&admin),
        ))
        .await?;
        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: envelope.clone(),
                public_key: key.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                first_administrator: Some(admin.clone()),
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

        let public_before = db
            .sql_json("select public.installation_capabilities()")
            .await?;
        assert_eq!(public_before["customer_ready"], false);

        let initial = read_receipt(&db, &admin).await?;
        assert_eq!(initial["state"], "active");
        for (field, expected_ts) in [
            ("issued_at", &terms.issued_at),
            ("starts_at", &terms.starts_at),
            ("expires_at", &terms.expires_at),
            ("grace_until", &terms.grace_until),
        ] {
            let actual_str = initial[field]
                .as_str()
                .ok_or_else(|| QaError::new(format!("missing timestamp field {field}")))?;
            assert_eq!(parse_iso_ms(actual_str)?, parse_iso_ms(expected_ts)?);
        }
        assert_eq!(
            initial["seats"],
            json!({ "limit": 12, "occupied": 1, "available": 11 })
        );
        assert_eq!(
            initial["storage"],
            json!({
                "limit_bytes": 1_000,
                "used_bytes": 0,
                "available_bytes": 1_000,
            })
        );
        assert_eq!(initial["api_requests_per_minute"], 75);
        let initial_json = serde_json::to_string(&initial)?;
        assert!(!initial_json.contains(&terms.installation_id));
        assert!(!initial_json.contains(&terms.release_commit));

        let users = [
            (&manager, "management"),
            (&teacher, "lecturer"),
            (&learner, "participant"),
            (&guest, "guest"),
            (&inactive, "admin"),
            (&unconfirmed, "admin"),
            (&outsider, "client"),
        ];
        let auth_values = users
            .iter()
            .map(|(id, _)| {
                let confirmed = if id.as_str() == unconfirmed.as_str() {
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
            "insert into auth.users(id,email,email_confirmed_at) values\n      {auth_values};\n      insert into public.user_roles(user_id,role) values\n      {role_values};\n      insert into public.user_roles(user_id,role) values({},'management');\n      update public.profiles set active=false where id={};",
            q(&teacher),
            q(&inactive),
        ))
        .await?;

        for (id, _) in &users {
            let err = read_receipt(&db, id).await.unwrap_err();
            assert!(err.matches("42501"), "{err}");
        }
        let err = as_rpc(&db, &admin, "academy_licence_receipt", "", "GET", "public")
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");
        let err = as_rpc(&db, &admin, "academy_licence_receipt", "", "POST", "private")
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.academy_licence_receipt()','execute')",
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('service_role','public.academy_licence_receipt()','execute')",
            )
            .await?,
            "f"
        );

        let held_raw = as_rpc(
            &db,
            &admin,
            "reserve_academy_account",
            &format!(
                "{},'reserved@example.invalid','Fictional account','lecturer',null,'password'",
                q(&random_uuid())
            ),
            "POST",
            "public",
        )
        .await?;
        let held: Value = serde_json::from_str(&held_raw)?;
        assert_eq!(held["status"], "reserved");

        let document = random_uuid();
        let client_a = random_uuid();
        let client_b = random_uuid();
        db.sql(&format!(
            "\n      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id,deleted_at)\n      values({doc},{teacher},{teacher},'personal','material','Private fixture.txt','text/plain',50,'clean',{ca},now());\n      insert into public.document_versions(document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status)\n      values({doc},{teacher},{ca},1,'fixture/retained','Private fixture.txt','text/plain',50,'clean'),\n        ({doc},{teacher},{cb},2,'fixture/pending','Pending fixture.txt','text/plain',30,'quarantined');",
            doc = q(&document),
            teacher = q(&teacher),
            ca = q(&client_a),
            cb = q(&client_b),
        ))
        .await?;

        let current = read_receipt(&db, &admin).await?;
        assert_eq!(
            current["seats"],
            json!({ "limit": 12, "occupied": 8, "available": 4 })
        );
        assert_eq!(
            current["storage"],
            json!({
                "limit_bytes": 1_000,
                "used_bytes": 80,
                "available_bytes": 920,
            })
        );
        assert!(!serde_json::to_string(&current)?.contains("Private fixture.txt"));
        assert_eq!(
            db.sql_json("select public.installation_capabilities()").await?,
            public_before
        );

        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values({},'management');\n      delete from public.user_roles where user_id={} and role='admin';",
            q(&admin),
            q(&admin),
        ))
        .await?;
        let err = read_receipt(&db, &admin).await.unwrap_err();
        assert!(err.matches("42501"), "{err}");
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values({},'admin');",
            q(&admin),
        ))
        .await?;

        let renewed = AcademyTerms {
            issued_at: date_offset(now, -1.95)?,
            expires_at: date_offset(now, 20.0)?,
            grace_until: date_offset(now, 24.0)?,
            limits: AcademyLimits {
                api_requests_per_minute: 95,
                ..terms.limits.clone()
            },
            ..terms.clone()
        };
        let renewed_envelope = sign_academy_licence(&renewed, &key.signing_key)?;
        let inactive_now = parse_iso_ms(&renewed.grace_until)?;
        let err = renew_academy_installation_licence(
            &db,
            &envelope,
            &renewed_envelope,
            &key.verifying_key,
            &expected,
            Some(inactive_now),
        )
        .await
        .unwrap_err();
        assert!(err.matches("academy_install_renewal_inactive"), "{err}");

        // The DB clock also fences a candidate whose active window ended after
        // preflight or while the maintenance process was waiting to apply it.
        let ended = AcademyTerms {
            expires_at: date_offset(now, -0.5)?,
            grace_until: date_offset(now, -0.4)?,
            ..renewed.clone()
        };
        let ended_envelope = sign_academy_licence(&ended, &key.signing_key)?;
        let err = renew_academy_installation_licence(
            &db,
            &envelope,
            &ended_envelope,
            &key.verifying_key,
            &expected,
            Some(parse_iso_ms(&ended.starts_at)?),
        )
        .await
        .unwrap_err();
        assert!(
            err.matches("22023") || err.matches("Academy licence renewal is inactive"),
            "{err}"
        );
        assert_eq!(read_receipt(&db, &admin).await?, current);

        renew_academy_installation_licence(
            &db,
            &envelope,
            &renewed_envelope,
            &key.verifying_key,
            &expected,
            Some(now),
        )
        .await?;
        renew_academy_installation_licence(
            &db,
            &envelope,
            &renewed_envelope,
            &key.verifying_key,
            &expected,
            Some(now),
        )
        .await?;
        let written = db
            .sql("select xmin::text from private.installation_verified_licence")
            .await?;
        renew_academy_installation_licence(
            &db,
            &envelope,
            &renewed_envelope,
            &key.verifying_key,
            &expected,
            Some(parse_iso_ms(&renewed.expires_at)?),
        )
        .await?;
        renew_academy_installation_licence(
            &db,
            &envelope,
            &renewed_envelope,
            &key.verifying_key,
            &expected,
            Some(inactive_now),
        )
        .await?;
        assert_eq!(
            db.sql("select xmin::text from private.installation_verified_licence")
                .await?,
            written
        );
        let after_renewal = read_receipt(&db, &admin).await?;
        assert_eq!(after_renewal["api_requests_per_minute"], 95);
        assert_eq!(
            parse_iso_ms(
                after_renewal["expires_at"]
                    .as_str()
                    .ok_or_else(|| QaError::new("missing expires_at"))?
            )?,
            parse_iso_ms(&renewed.expires_at)?
        );
        assert_eq!(after_renewal["seats"], current["seats"]);
        assert_eq!(after_renewal["storage"], current["storage"]);

        let concurrent = AcademyTerms {
            issued_at: date_offset(now, -1.92)?,
            limits: AcademyLimits {
                api_requests_per_minute: 120,
                ..renewed.limits.clone()
            },
            ..renewed.clone()
        };
        let concurrent_envelope = sign_academy_licence(&concurrent, &key.signing_key)?;
        let err = renew_academy_installation_licence(
            &db,
            &envelope,
            &concurrent_envelope,
            &key.verifying_key,
            &expected,
            Some(now),
        )
        .await
        .unwrap_err();
        assert!(
            err.matches("40001") || err.matches("Academy licence changed concurrently"),
            "{err}"
        );
        assert_eq!(read_receipt(&db, &admin).await?, after_renewal);

        let grace = AcademyTerms {
            issued_at: date_offset(now, -1.9)?,
            starts_at: date_offset(now, -1.8)?,
            expires_at: date_offset(now, -0.5)?,
            grace_until: date_offset(now, 2.0)?,
            limits: AcademyLimits {
                seat_count: 6,
                storage_bytes: 64,
                ..terms.limits.clone()
            },
            ..terms.clone()
        };
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&serde_json::to_string(&grace)?)
        ))
        .await?;
        let reduced = read_receipt(&db, &admin).await?;
        assert_eq!(reduced["state"], "grace");
        assert_eq!(
            reduced["seats"],
            json!({ "limit": 6, "occupied": 8, "available": 0 })
        );
        assert_eq!(
            reduced["storage"],
            json!({
                "limit_bytes": 64,
                "used_bytes": 80,
                "available_bytes": 0,
            })
        );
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
        let err = read_receipt(&db, &admin).await.unwrap_err();
        assert!(err.matches("42501"), "{err}");

        println!(
            "PASS {edition} first-admin seat, retained users/storage accounting, signed same-release renewal and exact retry, grace and admin-only projection"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_licence_receipt() {
    if !qa::require_portal_test_mode("db_academy_licence_receipt") {
        return;
    }
    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .unwrap_or_else(|err| panic!("db_academy_licence_receipt ({edition}) failed: {err}"));
    }
}
