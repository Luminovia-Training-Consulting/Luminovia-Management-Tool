//! Ported from `scripts/academy-logo-db-tests.mjs`.
//! Verify the exact public logo projection and role, version and licence write boundaries.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    academy::{
        AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
        PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
        prepare_academy_installation, sign_academy_licence,
    },
    contracts::{ContractValidator, assert_zod_schema},
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

const PNG_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGOQTDkBAAHfAUZ76qvRAAAAAElFTkSuQmCC";
const READ_NAME: &str = "academy_public_logo";
const WRITE_NAME: &str = "check_academy_logo_write";
const CLEAR_NAME: &str = "clear_academy_public_logo";
const PUBLISH_NAME: &str = "publish_academy_scanned_logo";

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

fn gate(name: &str, method: &str, profile: &str) -> String {
    let headers = json!({ "accept-profile": profile }).to_string();
    format!(
        "set local request.path={}; set local request.method={};\n    set local request.headers={};\n    select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(method),
        q(&headers),
    )
}

async fn read_public_logo(
    db: &TestDatabase,
    method: &str,
    profile: &str,
) -> Result<String, QaError> {
    db.sql(&format!(
        "begin; set local role anon; {} select public.{READ_NAME}(); commit;",
        gate(READ_NAME, method, profile),
    ))
    .await
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_logo", move |db| async move {
        let edition = edition_owned.as_str();
        let png = STANDARD
            .decode(PNG_BASE64)
            .map_err(|err| QaError::new(format!("Invalid fixture PNG base64: {err}")))?;
        let admin = random_uuid();
        let learner = random_uuid();
        let manager = random_uuid();

        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "50".repeat(20),
            issued_at: date_offset(now, -2.0)?,
            starts_at: date_offset(now, -1.0)?,
            expires_at: date_offset(now, 4.0)?,
            grace_until: date_offset(now, 5.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 5,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 50,
            },
        };
        let vendor = AcademyKeyPair::generate()?;
        let envelope = sign_academy_licence(&terms, &vendor.signing_key)?;
        let expected = AcademyExpected::from(&terms);

        assert_eq!(read_public_logo(&db, "GET", "public").await?, "");

        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: envelope.clone(),
                public_key: vendor.verifying_key,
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
                public_key: vendor.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                enabled: true,
                release_pdf_brand: None,
            },
        )
        .await?;

        let user_rows = [&admin, &learner, &manager]
            .into_iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "\n      insert into auth.users(id,email,email_confirmed_at) values {user_rows};\n      insert into public.user_roles(user_id,role) values ({},'admin'),({},'participant'),({},'management');\n    ",
            q(&admin),
            q(&learner),
            q(&manager),
        ))
        .await?;

        let academy = ContractValidator::academy();
        let read_route = format!("/rest/v1/rpc/{READ_NAME}");

        let current = || {
            let db = db.clone();
            let read_route = read_route.clone();
            async move {
                let raw = read_public_logo(&db, "GET", "public").await?;
                let value: Value = serde_json::from_str(&raw)?;
                assert_zod_schema("academyPublicLogo", &value)?;
                academy.validate_path_response(&read_route, "get", 200, &value)?;
                Ok::<Value, QaError>(value)
            }
        };

        let service_call = |revision: i64, bytes: &[u8]| -> String {
            format!(
                "select public.{PUBLISH_NAME}({},{revision},{},'Fictional scanner 1');",
                q(&admin),
                q(&encode_hex(bytes)),
            )
        };

        let publish = |revision: i64, bytes: &[u8]| {
            let db = db.clone();
            let call = service_call(revision, bytes);
            let read_route = read_route.clone();
            async move {
                let raw = db
                    .sql(&format!(
                        "begin; set local role service_role; {} {call} commit;",
                        gate(PUBLISH_NAME, "POST", "public"),
                    ))
                    .await?;
                let value: Value = serde_json::from_str(&raw)?;
                academy.validate_path_response(&read_route, "get", 200, &value)?;
                Ok::<Value, QaError>(value)
            }
        };

        let clear = |who: &str, revision: i64| {
            let db = db.clone();
            let who = who.to_owned();
            async move {
                db.actor(
                    &who,
                    &format!(
                        "{} select public.{CLEAR_NAME}({revision});",
                        gate(CLEAR_NAME, "POST", "public"),
                    ),
                )
                .await
            }
        };

        let check = |who: &str, revision: i64| {
            let db = db.clone();
            let who = who.to_owned();
            async move {
                db.actor(
                    &who,
                    &format!(
                        "{} select public.{WRITE_NAME}({revision});",
                        gate(WRITE_NAME, "POST", "public"),
                    ),
                )
                .await
            }
        };

        let package_logo = json!({
            "installation_id": terms.installation_id,
            "version": 0,
            "png_base64": null,
        });
        let saved = json!({
            "installation_id": terms.installation_id,
            "version": 1,
            "png_base64": PNG_BASE64,
        });

        assert_eq!(current().await?, package_logo);

        let err = read_public_logo(&db, "POST", "public")
            .await
            .expect_err("POST on public logo must fail 42501");
        assert!(err.matches("42501"), "{err}");

        let err = read_public_logo(&db, "GET", "private")
            .await
            .expect_err("private profile must fail 42501");
        assert!(err.matches("42501"), "{err}");

        let err = db
            .actor(&admin, &service_call(0, &png))
            .await
            .expect_err("authenticated actor must not call publish directly");
        assert!(err.matches("42501"), "{err}");

        for who in [&manager, &learner] {
            let err = check(who, 0)
                .await
                .expect_err("non-admin check must fail 42501");
            assert!(err.matches("42501"), "{err}");
            let err = clear(who, 0)
                .await
                .expect_err("non-admin clear must fail 42501");
            assert!(err.matches("42501"), "{err}");
        }

        check(&admin, 0).await?;

        let err = publish(0, &[0_u8; 60])
            .await
            .expect_err("too-small PNG must fail 23514");
        assert!(err.matches("23514"), "{err}");

        let oversize = vec![0_u8; 262_145];
        let err = publish(0, &oversize)
            .await
            .expect_err("oversize PNG must fail 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(publish(0, &png).await?, saved);
        assert_eq!(current().await?, saved);

        let err = clear(&admin, 0)
            .await
            .expect_err("stale revision clear must fail PT409");
        assert!(err.matches("PT409"), "{err}");

        let (pub_res, clr_res) = tokio::join!(publish(1, &png), clear(&admin, 1));
        let fulfilled = usize::from(pub_res.is_ok()) + usize::from(clr_res.is_ok());
        assert_eq!(fulfilled, 1);
        let losing = pub_res
            .err()
            .or_else(|| clr_res.err())
            .expect("one contender must lose");
        assert!(losing.matches("PT409"), "expected PT409, got {losing}");

        db.sql(&format!(
            "delete from public.user_roles where role='admin' and user_id={}",
            q(&admin)
        ))
        .await?;
        let err = publish(2, &png)
            .await
            .expect_err("revoked admin publish must fail 42501");
        assert!(err.matches("42501"), "{err}");
        let err = clear(&admin, 2)
            .await
            .expect_err("revoked admin clear must fail 42501");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'admin')",
            q(&admin)
        ))
        .await?;
        assert_eq!(
            publish(2, &png).await?,
            json!({
                "installation_id": terms.installation_id,
                "version": 3,
                "png_base64": PNG_BASE64,
            })
        );

        let grace = AcademyTerms {
            issued_at: date_offset(now, -1.0)?,
            starts_at: date_offset(now, -0.9)?,
            expires_at: date_offset(now, -0.5)?,
            ..terms.clone()
        };
        let grace_json = serde_json::to_string(&grace)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&grace_json)
        ))
        .await?;

        assert_eq!(
            current().await?,
            json!({
                "installation_id": terms.installation_id,
                "version": 3,
                "png_base64": PNG_BASE64,
            })
        );
        for res in [
            check(&admin, 3).await.map(|_| ()),
            publish(3, &png).await.map(|_| ()),
            clear(&admin, 3).await.map(|_| ()),
        ] {
            let err = res.expect_err("grace write must fail 42501");
            assert!(err.matches("42501"), "{err}");
        }

        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='academy.logo.changed'")
                .await?,
            "3"
        );
        println!(
            "PASS {edition} exact public PNG and version; private scanner path, current role, conflict and grace boundaries"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_logo_customer_managed() {
    if !qa::require_portal_test_mode("db_academy_logo_customer_managed") {
        return;
    }
    run_edition("customer-managed")
        .await
        .expect("db_academy_logo_customer_managed failed");
}

#[tokio::test]
async fn db_academy_logo_customer_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_logo_customer_self_hosted") {
        return;
    }
    run_edition("customer-self-hosted")
        .await
        .expect("db_academy_logo_customer_self_hosted failed");
}
