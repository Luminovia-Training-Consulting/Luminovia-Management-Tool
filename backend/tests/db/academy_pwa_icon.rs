//! Ported from `scripts/academy-pwa-icon-db-tests.mjs`.
//! Native PostgreSQL checks for exact private assets and the versioned public preview.

use std::io::Write;

use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, Crc, write::ZlibEncoder};
use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    academy::{
        AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
        PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
        prepare_academy_installation, sign_academy_licence,
    },
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

const SCANNER_RECEIPT: &str = "array['Luminovia file format validation v1','Luminovia file format validation v1','Luminovia file format validation v1']";

fn png_chunk(chunk_type: &[u8; 4], content: &[u8]) -> Result<Vec<u8>, QaError> {
    let len = u32::try_from(content.len()).map_err(|_| QaError::new("PNG chunk too large"))?;
    let mut crc = Crc::new();
    crc.update(chunk_type);
    crc.update(content);
    let mut result = Vec::with_capacity(content.len() + 12);
    result.extend_from_slice(&len.to_be_bytes());
    result.extend_from_slice(chunk_type);
    result.extend_from_slice(content);
    result.extend_from_slice(&crc.sum().to_be_bytes());
    Ok(result)
}

fn png(edge: u32, shade: u8) -> Result<String, QaError> {
    let mut header = [0_u8; 13];
    header[0..4].copy_from_slice(&edge.to_be_bytes());
    header[4..8].copy_from_slice(&edge.to_be_bytes());
    header[8] = 8;
    header[9] = 2;

    let mut pixels = vec![0_u8; (edge as usize * 3 + 1) * edge as usize];
    pixels[1] = shade;

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&pixels)?;
    let compressed = encoder.finish()?;

    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    out.extend_from_slice(&png_chunk(b"IHDR", &header)?);
    out.extend_from_slice(&png_chunk(b"IDAT", &compressed)?);
    out.extend_from_slice(&png_chunk(b"IEND", &[])?);
    Ok(STANDARD.encode(out))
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

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

async fn read_rpc(
    db: &TestDatabase,
    name: &str,
    args: &str,
    method: &str,
    role: &str,
    profile: &str,
) -> Result<String, QaError> {
    db.sql(&format!(
        "begin; set local role {role}; {} select public.{name}({args}); commit;",
        gate(name, method, profile)
    ))
    .await
}

async fn asset(db: &TestDatabase, variant: &str, version: Option<i64>) -> Result<String, QaError> {
    let ver_sql = version.map_or_else(|| "null".to_owned(), |v| v.to_string());
    read_rpc(
        db,
        "read_academy_pwa_icon",
        &format!("{},{ver_sql}", q(variant)),
        "POST",
        "service_role",
        "public",
    )
    .await
}

async fn manifest(db: &TestDatabase) -> Result<String, QaError> {
    read_rpc(
        db,
        "academy_pwa_manifest",
        "",
        "GET",
        "service_role",
        "public",
    )
    .await
}

async fn call_actor(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "{} select public.{name}({args});",
            gate(name, "POST", "public")
        ),
    )
    .await
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_pwa_icon", move |db| async move {
        let edition = edition_owned.as_str();
        let icons = [png(192, 18)?, png(512, 125)?, png(512, 77)?];
        let admin = random_uuid();
        let learner = random_uuid();
        let manager = random_uuid();
        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "52".repeat(20),
            issued_at: date_offset(now, -4.0)?,
            starts_at: date_offset(now, -3.0)?,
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

        let metadata = || {
            let db = db.clone();
            async move {
                let raw = read_rpc(&db, "academy_pwa_icon", "", "GET", "anon", "public").await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let publish = |revision: i64, assets: [String; 3], receipts: &'static str| {
            let db = db.clone();
            let admin = admin.clone();
            async move {
                let args = format!(
                    "{},{revision},{},{},{},{receipts}",
                    q(&admin),
                    q(&assets[0]),
                    q(&assets[1]),
                    q(&assets[2]),
                );
                let raw = read_rpc(
                    &db,
                    "publish_academy_scanned_pwa_icon",
                    &args,
                    "POST",
                    "service_role",
                    "public",
                )
                .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let saved = |version: i64, custom: bool| {
            json!({
                "installation_id": terms.installation_id,
                "version": version,
                "custom": custom,
            })
        };

        assert_eq!(
            read_rpc(&db, "academy_pwa_icon", "", "GET", "anon", "public").await?,
            ""
        );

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
            "\n      insert into auth.users(id,email,email_confirmed_at) values {user_rows};\n      insert into public.user_roles(user_id,role) values ({},'admin'),({},'participant'),({},'management');\n      select private.pin_academy_pdf_release_brand({},{},'Fictional School','School','#1a2b3c');\n    ",
            q(&admin),
            q(&learner),
            q(&manager),
            q(&terms.installation_id),
            q(&terms.release_commit),
        ))
        .await?;

        assert_eq!(metadata().await?, saved(0, false));
        assert_eq!(manifest(&db).await?, "");
        assert_eq!(asset(&db, "icon_192", None).await?, "");

        for name in ["academy_pwa_manifest", "read_academy_pwa_icon"] {
            let args = if name == "read_academy_pwa_icon" {
                q("icon_192")
            } else {
                String::new()
            };
            let err = read_rpc(&db, name, &args, "GET", "anon", "public")
                .await
                .expect_err("anon cannot call private PWA RPC");
            assert!(err.matches("42501"), "expected 42501, got: {err}");
            let err = db
                .actor(&admin, &format!("select public.{name}({args})"))
                .await
                .expect_err("admin cannot call service-only PWA RPC");
            assert!(err.matches("42501"), "expected 42501, got: {err}");
        }

        let err = read_rpc(
            &db,
            "academy_pwa_manifest",
            "",
            "POST",
            "service_role",
            "public",
        )
        .await
        .expect_err("POST on academy_pwa_manifest denied");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        let err = read_rpc(
            &db,
            "academy_pwa_manifest",
            "",
            "GET",
            "service_role",
            "private",
        )
        .await
        .expect_err("private profile on academy_pwa_manifest denied");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        let err = read_rpc(&db, "academy_pwa_icon", "", "POST", "anon", "public")
            .await
            .expect_err("POST on academy_pwa_icon denied");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        let err = read_rpc(&db, "academy_pwa_icon", "", "GET", "anon", "private")
            .await
            .expect_err("private profile on academy_pwa_icon denied");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        let err = db
            .actor(
                &admin,
                &format!(
                    "select public.publish_academy_scanned_pwa_icon({},0,{},{},{},{SCANNER_RECEIPT})",
                    q(&admin),
                    q(&icons[0]),
                    q(&icons[1]),
                    q(&icons[2]),
                ),
            )
            .await
            .expect_err("admin cannot invoke publish_academy_scanned_pwa_icon directly");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        for who in [&learner, &manager] {
            let err = call_actor(&db, who, "check_academy_pwa_icon_write", "0")
                .await
                .expect_err("non-admin cannot check_academy_pwa_icon_write");
            assert!(err.matches("42501"), "expected 42501, got: {err}");
            let err = call_actor(&db, who, "clear_academy_pwa_icon", "0")
                .await
                .expect_err("non-admin cannot clear_academy_pwa_icon");
            assert!(err.matches("42501"), "expected 42501, got: {err}");
        }

        call_actor(&db, &admin, "check_academy_pwa_icon_write", "0").await?;

        let err = publish(
            0,
            [icons[1].clone(), icons[1].clone(), icons[2].clone()],
            SCANNER_RECEIPT,
        )
        .await
        .expect_err("wrong 192 icon dimensions must fail check constraint");
        assert!(err.matches("23514"), "expected 23514, got: {err}");

        let err = publish(
            0,
            [icons[0].clone(), "broken".to_owned(), icons[2].clone()],
            SCANNER_RECEIPT,
        )
        .await
        .expect_err("corrupt base64/png must fail");
        assert!(err.matches("22023"), "expected 22023, got: {err}");

        let err = publish(
            0,
            icons.clone(),
            "array['Luminovia file format validation v1',null,'Luminovia file format validation v1']",
        )
        .await
        .expect_err("null scanner receipt must fail");
        assert!(err.matches("22023"), "expected 22023, got: {err}");

        assert_eq!(metadata().await?, saved(0, false));
        assert_eq!(
            publish(0, icons.clone(), SCANNER_RECEIPT).await?,
            saved(1, true)
        );
        assert_eq!(metadata().await?, saved(1, true));

        let (a0, a1, a2) = tokio::join!(
            asset(&db, "icon_192", Some(1)),
            asset(&db, "icon_512", Some(1)),
            asset(&db, "maskable_512", Some(1)),
        );
        assert_eq!([a0?, a1?, a2?], icons);
        assert_eq!(asset(&db, "icon_192", Some(0)).await?, "");
        assert_eq!(asset(&db, "other", Some(1)).await?, "");
        assert_eq!(asset(&db, "icon_192", None).await?, icons[0]);
        assert_eq!(
            serde_json::from_str::<Value>(&manifest(&db).await?)?,
            json!({
                "version": 1,
                "name": "Fictional School",
                "short_name": "School",
                "theme_color": "#1a2b3c",
            })
        );

        call_actor(
            &db,
            &admin,
            "save_academy_public_branding",
            "0,'Fictional Learning','Learning','#abcdef'",
        )
        .await?;
        assert_eq!(
            serde_json::from_str::<Value>(&manifest(&db).await?)?,
            json!({
                "version": 1,
                "name": "Fictional Learning",
                "short_name": "Learning",
                "theme_color": "#abcdef",
            })
        );

        let (res_pub, res_clear) = tokio::join!(
            publish(1, icons.clone(), SCANNER_RECEIPT),
            call_actor(&db, &admin, "clear_academy_pwa_icon", "1"),
        );
        let mut fulfilled = 0_usize;
        let mut rejected_err = None;
        match res_pub {
            Ok(_) => fulfilled += 1,
            Err(err) => rejected_err = Some(err),
        }
        match res_clear {
            Ok(_) => fulfilled += 1,
            Err(err) => rejected_err = Some(err),
        }
        assert_eq!(fulfilled, 1);
        let conflict = rejected_err.expect("one contender must fail with PT409");
        assert!(conflict.matches("PT409"), "expected PT409, got: {conflict}");

        assert_eq!(metadata().await?["version"], 2);
        assert_eq!(asset(&db, "icon_512", Some(1)).await?, "");

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='admin'",
            q(&admin)
        ))
        .await?;
        let err = publish(2, icons.clone(), SCANNER_RECEIPT)
            .await
            .expect_err("demoted admin cannot publish");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values({},'admin')",
            q(&admin)
        ))
        .await?;
        assert_eq!(
            publish(2, icons.clone(), SCANNER_RECEIPT).await?,
            saved(3, true)
        );
        assert_eq!(
            serde_json::from_str::<Value>(
                &call_actor(&db, &admin, "clear_academy_pwa_icon", "3").await?
            )?,
            saved(4, false)
        );
        assert_eq!(asset(&db, "icon_192", None).await?, "");
        assert_eq!(manifest(&db).await?, "");
        assert_eq!(
            publish(4, icons.clone(), SCANNER_RECEIPT).await?,
            saved(5, true)
        );

        let mut grace = terms.clone();
        grace.issued_at = date_offset(now, -2.0)?;
        grace.starts_at = date_offset(now, -1.0)?;
        grace.expires_at = date_offset(now, -0.5)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&serde_json::to_string(&grace)?)
        ))
        .await?;

        assert_eq!(metadata().await?, saved(5, true));
        assert_eq!(asset(&db, "maskable_512", Some(5)).await?, icons[2]);
        assert_eq!(
            serde_json::from_str::<Value>(&manifest(&db).await?)?["version"],
            5
        );

        let err = publish(5, icons, SCANNER_RECEIPT)
            .await
            .expect_err("grace period licence forbids publish");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        let err = call_actor(&db, &admin, "clear_academy_pwa_icon", "5")
            .await
            .expect_err("grace period licence forbids clear");
        assert!(err.matches("42501"), "expected 42501, got: {err}");

        assert_eq!(
            db.sql(
                "select count(*) from public.audit_events where action='academy.pwa_icon.changed'"
            )
            .await?,
            "5"
        );

        println!(
            "PASS {edition} private PWA bytes, signed licence, admin authorization, atomic versioning, branding and clear"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_pwa_icon_managed() {
    if !qa::require_portal_test_mode("db_academy_pwa_icon_managed") {
        return;
    }
    run_edition("customer-managed")
        .await
        .expect("db_academy_pwa_icon_managed failed");
}

#[tokio::test]
async fn db_academy_pwa_icon_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_pwa_icon_self_hosted") {
        return;
    }
    run_edition("customer-self-hosted")
        .await
        .expect("db_academy_pwa_icon_self_hosted failed");
}
