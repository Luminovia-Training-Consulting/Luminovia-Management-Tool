//! Ported from `scripts/academy-branding-db-tests.mjs`.
//! Validates the public projection and the licence, role, and revision boundaries.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::{ContractValidator, assert_zod_schema};
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

fn opt_sql(val: Option<&str>) -> String {
    match val {
        Some(s) => q(s),
        None => "null".to_owned(),
    }
}

async fn run_academy_branding_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_branding", move |db| async move {
        let edition = edition_owned.as_str();
        let admin = random_uuid();
        let manager = random_uuid();
        let participant = random_uuid();
        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "4b".repeat(20),
            issued_at: date_offset(now, -2.0)?,
            starts_at: date_offset(now, -1.0)?,
            expires_at: date_offset(now, 4.0)?,
            grace_until: date_offset(now, 5.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 5,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 60,
            },
        };
        let key = AcademyKeyPair::generate()?;
        let envelope = sign_academy_licence(&terms, &key.signing_key)?;
        let expected = AcademyExpected::from(&terms);

        let public_read = |method: &str, profile: &str, name: &str| {
            let db = db.clone();
            let headers = json!({ "accept-profile": profile }).to_string();
            let stmt = format!(
                "begin; set local role anon;\
                 set local request.path={};\
                 set local request.method={};\
                 set local request.headers={};\
                 select public.require_portal_access(); select public.{name}(); commit;",
                q(&format!("/rpc/{name}")),
                q(method),
                q(&headers),
            );
            async move { db.sql(&stmt).await }
        };

        assert_eq!(
            public_read("GET", "public", "academy_public_branding").await?,
            ""
        );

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

        let user_values = [&admin, &manager, &participant]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = [
            (&admin, "admin"),
            (&manager, "management"),
            (&participant, "participant"),
        ]
        .iter()
        .map(|(id, role)| format!("({},{})", q(id), q(role)))
        .collect::<Vec<_>>()
        .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {user_values};\
             insert into public.user_roles(user_id,role) values {role_values};"
        ))
        .await?;

        let defaults = json!({
            "installation_id": terms.installation_id,
            "version": 0,
            "name": null,
            "short_name": null,
            "theme_color": null,
        });
        let academy = ContractValidator::academy();

        let read = || {
            async {
                let raw = public_read("GET", "public", "academy_public_branding").await?;
                let value: Value = serde_json::from_str(&raw)?;
                academy.validate_path_response(
                    "/rest/v1/rpc/academy_public_branding",
                    "get",
                    200,
                    &value,
                )?;
                assert_zod_schema("academyBrandingSettings", &value)?;
                Ok::<Value, QaError>(value)
            }
        };

        let save = |who: &str,
                    version: i64,
                    name: Option<&str>,
                    short_name: Option<&str>,
                    color: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let args = format!(
                "{version},{},{},{}",
                opt_sql(name),
                opt_sql(short_name),
                opt_sql(color),
            );
            let stmt = format!(
                "set local request.path='/rpc/save_academy_public_branding';\
                 set local request.method='POST'; select public.require_portal_access();\
                 select public.save_academy_public_branding({args});"
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                let value: Value = serde_json::from_str(&raw)?;
                academy.validate_path_response(
                    "/rest/v1/rpc/save_academy_public_branding",
                    "post",
                    200,
                    &value,
                )?;
                assert_zod_schema("academyBrandingSettings", &value)?;
                Ok::<Value, QaError>(value)
            }
        };

        let default_name = Some("  Fictional Lernakademie  ");
        let default_short = Some("Lernakademie");
        let default_color = Some("#21B097");

        assert_eq!(read().await?, defaults);
        let err = public_read("POST", "public", "academy_public_branding")
            .await
            .expect_err("POST on public branding should fail");
        assert!(err.matches("42501"), "{err}");
        let err = public_read("GET", "private", "academy_public_branding")
            .await
            .expect_err("private profile should fail");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .sql("begin; set local role anon; select public.save_academy_public_branding(0,'x','y','#000000'); commit;")
            .await
            .expect_err("anon save should fail");
        assert!(err.matches("42501"), "{err}");

        for who in [&manager, &participant] {
            let err = save(who, 0, default_name, default_short, default_color)
                .await
                .expect_err("non-admin save should fail");
            assert!(err.matches("42501"), "{err}");
        }
        for bad in [
            (Some("<b>Fictional</b>"), default_short, default_color),
            (
                Some("Fictional\u{202e}Academy"),
                default_short,
                default_color,
            ),
            (Some("Fictional"), None, default_color),
            (Some("Fictional"), Some("Academy"), Some("#1234")),
        ] {
            let err = save(&admin, 0, bad.0, bad.1, bad.2)
                .await
                .expect_err("invalid branding should fail 23514");
            assert!(err.matches("23514"), "{err}");
        }

        let saved = json!({
            "installation_id": terms.installation_id,
            "version": 1,
            "name": "Fictional Lernakademie",
            "short_name": "Lernakademie",
            "theme_color": "#21b097",
        });
        assert_eq!(
            save(&admin, 0, default_name, default_short, default_color).await?,
            saved
        );
        assert_eq!(read().await?, saved);

        let err = save(&admin, 0, default_name, default_short, default_color)
            .await
            .expect_err("stale version should fail PT409");
        assert!(err.matches("PT409"), "{err}");

        let (a1, a2) = tokio::join!(
            save(
                &admin,
                1,
                Some("First valid update"),
                default_short,
                default_color
            ),
            save(
                &admin,
                1,
                Some("Second valid update"),
                default_short,
                default_color
            ),
        );
        let attempts = [a1, a2];
        assert_eq!(attempts.iter().filter(|r| r.is_ok()).count(), 1);
        let losing = attempts
            .iter()
            .find_map(|r| r.as_ref().err())
            .expect("one concurrent write must lose");
        assert!(losing.matches("PT409"), "{losing}");
        assert_eq!(read().await?["version"], 2);

        db.sql(&format!(
            "delete from public.user_roles where role='admin' and user_id={}",
            q(&admin)
        ))
        .await?;
        let err = save(&admin, 2, default_name, default_short, default_color)
            .await
            .expect_err("revoked admin should fail");
        assert!(err.matches("42501"), "{err}");
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'admin')",
            q(&admin)
        ))
        .await?;
        assert_eq!(
            save(&admin, 2, None, None, None).await?,
            json!({
                "installation_id": terms.installation_id,
                "version": 3,
                "name": null,
                "short_name": null,
                "theme_color": null,
            })
        );

        let empty_links = json!({
            "installation_id": terms.installation_id,
            "version": 0,
            "support_url": null,
            "privacy_url": null,
            "legal_url": null,
            "terms_url": null,
        });
        let published_links = json!({
            "installation_id": terms.installation_id,
            "version": 1,
            "support_url": "https://help.example.invalid/contact?language=de#mail",
            "privacy_url": "https://a-2.example.invalid/datenschutz",
            "legal_url": "https://example.invalid/imprint",
            "terms_url": "https://example.invalid/terms",
        });

        let links_route = "academy_public_brand_links";
        let save_links_route = "save_academy_public_brand_links";

        let read_links = || async {
            let raw = public_read("GET", "public", links_route).await?;
            let result: Value = serde_json::from_str(&raw)?;
            academy.validate_path_response(
                &format!("/rest/v1/rpc/{links_route}"),
                "get",
                200,
                &result,
            )?;
            assert_zod_schema("academyBrandLinkSettings", &result)?;
            Ok::<Value, QaError>(result)
        };

        let write_body = |version: i64, values: &Value| -> String {
            let args = [
                version.to_string(),
                opt_sql(values["support_url"].as_str()),
                opt_sql(values["privacy_url"].as_str()),
                opt_sql(values["legal_url"].as_str()),
                opt_sql(values["terms_url"].as_str()),
            ]
            .join(",");
            format!("select public.{save_links_route}({args});")
        };

        let save_links = |who: &str, version: i64, values: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let body_sql = write_body(version, values);
            let stmt = format!(
                "set local request.path={}; set local request.method='POST';\n            select public.require_portal_access(); {body_sql}",
                q(&format!("/rpc/{save_links_route}")),
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                let result: Value = serde_json::from_str(&raw)?;
                academy.validate_path_response(
                    &format!("/rest/v1/rpc/{save_links_route}"),
                    "post",
                    200,
                    &result,
                )?;
                Ok::<Value, QaError>(result)
            }
        };

        assert_eq!(read_links().await?, empty_links);
        let err = public_read("POST", "public", links_route)
            .await
            .expect_err("POST on links read should fail");
        assert!(err.matches("42501"), "{err}");
        let err = public_read("GET", "private", links_route)
            .await
            .expect_err("private profile on links read should fail");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .sql(&format!(
                "begin; set local role anon; {} commit;",
                write_body(0, &published_links)
            ))
            .await
            .expect_err("anon links save should fail");
        assert!(err.matches("42501"), "{err}");
        for who in [&manager, &participant] {
            let err = save_links(who, 0, &published_links)
                .await
                .expect_err("non-admin links save should fail");
            assert!(err.matches("42501"), "{err}");
        }

        let long_url = format!("https://support.example.invalid/{}", "x".repeat(500));
        for support_url in [
            "http://example.invalid/contact",
            "javascript:alert(1)",
            "https://admin@support.example.invalid",
            "https://support.example.invalid\\other.example.invalid",
            "https://support.example.invalid/line\n",
            "https://127.0.0.1/contact",
            long_url.as_str(),
        ] {
            let mut malformed = published_links.clone();
            malformed["support_url"] = Value::String(support_url.to_owned());
            assert!(assert_zod_schema("academyBrandLinkSettings", &malformed).is_err());
            let err = save_links(&admin, 0, &malformed)
                .await
                .expect_err("malformed link must fail 23514");
            assert!(err.matches("23514"), "{err}");
        }

        assert_eq!(
            save_links(&admin, 0, &published_links).await?,
            published_links
        );
        assert_eq!(read_links().await?, published_links);
        let err = save_links(&admin, 0, &published_links)
            .await
            .expect_err("stale links version should fail");
        assert!(err.matches("PT409"), "{err}");

        let (c1, c2) = tokio::join!(
            save_links(&admin, 1, &empty_links),
            save_links(&admin, 1, &empty_links),
        );
        let clear_attempts = [c1, c2];
        assert_eq!(clear_attempts.iter().filter(|r| r.is_ok()).count(), 1);
        let clear_err = clear_attempts
            .iter()
            .find_map(|r| r.as_ref().err())
            .expect("one concurrent clear must fail");
        assert!(clear_err.matches("PT409"), "{clear_err}");
        let mut expected_cleared = empty_links.clone();
        expected_cleared["version"] = json!(2);
        assert_eq!(read_links().await?, expected_cleared);

        db.sql(&format!(
            "delete from public.user_roles where role='admin' and user_id={}",
            q(&admin)
        ))
        .await?;
        let err = save_links(&admin, 2, &published_links)
            .await
            .expect_err("revoked admin links save should fail");
        assert!(err.matches("42501"), "{err}");
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'admin')",
            q(&admin)
        ))
        .await?;
        let mut retained = published_links.clone();
        retained["version"] = json!(3);
        assert_eq!(save_links(&admin, 2, &published_links).await?, retained);

        let combined_route = "save_academy_white_label";
        let combined_brand = json!({
            "installation_id": terms.installation_id,
            "version": 4,
            "name": "Fictional Academy Portal",
            "short_name": "Fictional Academy",
            "theme_color": "#123456",
        });
        let mut combined_links = retained.clone();
        combined_links["version"] = json!(4);
        combined_links["support_url"] = json!("https://support.example.invalid/new");

        let save_combined =
            |who: &str, brand_version: i64, links_version: i64, brand: &Value, values: &Value| {
                let db = db.clone();
                let who = who.to_owned();
                let args = [
                    brand_version.to_string(),
                    links_version.to_string(),
                    opt_sql(brand["name"].as_str()),
                    opt_sql(brand["short_name"].as_str()),
                    opt_sql(brand["theme_color"].as_str()),
                    opt_sql(values["support_url"].as_str()),
                    opt_sql(values["privacy_url"].as_str()),
                    opt_sql(values["legal_url"].as_str()),
                    opt_sql(values["terms_url"].as_str()),
                ]
                .join(",");
                let stmt = format!(
                    "set local request.path={}; set local request.method='POST';\n          select public.require_portal_access(); select public.{combined_route}({args});",
                    q(&format!("/rpc/{combined_route}")),
                );
                async move {
                    let raw = db.actor(&who, &stmt).await?;
                    let result: Value = serde_json::from_str(&raw)?;
                    academy.validate_path_response(
                        &format!("/rest/v1/rpc/{combined_route}"),
                        "post",
                        200,
                        &result,
                    )?;
                    Ok::<Value, QaError>(result)
                }
            };

        for who in [&manager, &participant] {
            let err = save_combined(who, 3, 3, &combined_brand, &combined_links)
                .await
                .expect_err("non-admin combined save should fail");
            assert!(err.matches("42501"), "{err}");
        }
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.save_academy_white_label(integer,integer,text,text,text,text,text,text,text)','execute')"
            )
            .await?,
            "f"
        );
        let err = save_combined(&admin, 3, 2, &combined_brand, &combined_links)
            .await
            .expect_err("stale links version should fail PT409");
        assert!(err.matches("PT409"), "{err}");

        let mut bad_combined_links = combined_links.clone();
        bad_combined_links["support_url"] = json!("http://example.invalid/support");
        let err = save_combined(&admin, 3, 3, &combined_brand, &bad_combined_links)
            .await
            .expect_err("invalid combined link should fail 23514");
        assert!(err.matches("23514"), "{err}");

        let mut v3_brand = defaults.clone();
        v3_brand["version"] = json!(3);
        assert_eq!(read().await?, v3_brand);
        assert_eq!(read_links().await?, retained);
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='academy.white_label.changed'")
                .await?,
            "0"
        );

        let combined = json!({ "branding": combined_brand, "links": combined_links });
        let (r1, r2) = tokio::join!(
            save_combined(&admin, 3, 3, &combined_brand, &combined_links),
            save_combined(&admin, 3, 3, &combined_brand, &combined_links),
        );
        assert_eq!(vec![r1?, r2?], vec![combined.clone(), combined.clone()]);
        assert_eq!(
            save_combined(&admin, 3, 3, &combined_brand, &combined_links).await?,
            combined
        );
        assert_eq!(
            save_combined(&admin, 4, 4, &combined_brand, &combined_links).await?,
            combined
        );

        let mut outdated_brand = combined_brand.clone();
        outdated_brand["name"] = json!("Outdated portal");
        let err = save_combined(&admin, 3, 3, &outdated_brand, &combined_links)
            .await
            .expect_err("outdated combined update should fail PT409");
        assert!(err.matches("PT409"), "{err}");

        assert_eq!(
            db.sql_json(
                "select details from public.audit_events where action='academy.white_label.changed'"
            )
            .await?,
            json!({ "fields": ["name", "short_name", "theme_color", "support_url"] })
        );

        let activity_route = "/rest/v1/rpc/admin_audit_events";
        let activity = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            async move {
                db.actor(
                    &who,
                    "set local request.path='/rpc/admin_audit_events'; set local request.method='POST';\n        select public.require_portal_access();\n        select public.admin_audit_events(p_action=>'academy.white_label.changed');",
                )
                .await
            }
        };
        let err = activity(&participant)
            .await
            .expect_err("participant audit read should fail");
        assert!(err.matches("42501"), "{err}");

        let audit: Value = serde_json::from_str(&activity(&admin).await?)?;
        academy.validate_path_response(activity_route, "post", 200, &audit)?;
        let management_audit: Value = serde_json::from_str(&activity(&manager).await?)?;
        academy.validate_path_response(activity_route, "post", 200, &management_audit)?;

        assert_eq!(audit["can_clear"], true);
        assert_eq!(management_audit["can_clear"], false);
        assert_eq!(management_audit["items"], audit["items"]);
        let audit_items = audit["items"].as_array().expect("audit items array");
        assert_eq!(audit_items.len(), 1);
        assert_eq!(audit_items[0]["resource_id"], terms.installation_id);
        assert_eq!(
            audit_items[0]["changed_fields"],
            json!(["name", "short_name", "support_url", "theme_color"])
        );
        let audit_serialized = audit.to_string();
        assert!(
            !audit_serialized.contains("Fictional Academy Portal")
                && !audit_serialized.contains("support.example")
        );

        let export_activity = |who: &str, method: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let from = audit["from"].as_str().unwrap_or_default().to_owned();
            let to = audit["to"].as_str().unwrap_or_default().to_owned();
            let stmt = format!(
                "set local request.path='/rpc/export_admin_audit_events'; set local request.method={};\n      select public.require_portal_access();\n      select public.export_admin_audit_events({},{},'academy.white_label.changed','');",
                q(method),
                q(&from),
                q(&to),
            );
            async move { db.actor_json(&who, &stmt).await }
        };
        let err = export_activity(&participant, "GET")
            .await
            .expect_err("participant export should fail");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(export_activity(&admin, "GET").await?["items"], audit["items"]);
        assert_eq!(
            export_activity(&manager, "POST").await?["items"],
            management_audit["items"]
        );

        let clear_activity = |who: &str, method: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local request.path='/rpc/clear_administration_activity'; set local request.method={};\n       select public.require_portal_access(); select public.clear_administration_activity(true);",
                q(method)
            );
            async move { db.actor(&who, &stmt).await }
        };
        for (who, method) in [
            (&participant, "POST"),
            (&manager, "POST"),
            (&admin, "GET"),
        ] {
            let err = clear_activity(who, method)
                .await
                .expect_err("unauthorized clear should fail");
            assert!(err.matches("42501"), "{err}");
        }
        let cleared: Value = serde_json::from_str(&clear_activity(&admin, "POST").await?)?;
        academy.validate_path_response(
            "/rest/v1/rpc/clear_administration_activity",
            "post",
            200,
            &cleared,
        )?;
        assert!(cleared["removed"].as_i64().unwrap_or(0) >= 1);

        let after_clear: Value = serde_json::from_str(&activity(&manager).await?)?;
        academy.validate_path_response(activity_route, "post", 200, &after_clear)?;
        assert_eq!(after_clear["items"], json!([]));
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='academy.white_label.changed'")
                .await?,
            "1"
        );

        let record_auth_mail = |method: &str| {
            let db = db.clone();
            let stmt = format!(
                "begin; set local role service_role;\n      set local request.method={}; set local request.path='/rpc/record_auth_mail_activity';\n      select public.require_portal_access(); select public.record_auth_mail_activity('accepted'); commit;",
                q(method)
            );
            async move { db.sql(&stmt).await }
        };
        let err = record_auth_mail("GET")
            .await
            .expect_err("GET auth mail activity should fail");
        assert!(err.matches("42501"), "{err}");
        record_auth_mail("POST").await?;
        assert_eq!(
            db.sql("select count(*) from private.administration_activity where action='mail.auth.accepted'")
                .await?,
            "1"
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

        assert_eq!(read().await?, combined_brand);
        let err = save(&admin, 4, default_name, default_short, default_color)
            .await
            .expect_err("grace save branding should fail");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(read_links().await?, combined_links);
        let err = save_links(&admin, 4, &published_links)
            .await
            .expect_err("grace save links should fail");
        assert!(err.matches("42501"), "{err}");
        let err = save_combined(&admin, 4, 4, &combined_brand, &combined_links)
            .await
            .expect_err("grace save combined should fail");
        assert!(err.matches("42501"), "{err}");

        let grace_audit: Value = serde_json::from_str(&activity(&admin).await?)?;
        academy.validate_path_response(activity_route, "post", 200, &grace_audit)?;
        assert_eq!(grace_audit["can_clear"], false);
        assert_eq!(
            export_activity(&admin, "GET").await?["items"],
            grace_audit["items"]
        );
        assert_eq!(
            export_activity(&manager, "POST").await?["items"],
            grace_audit["items"]
        );
        let err = clear_activity(&admin, "POST")
            .await
            .expect_err("grace clear activity should fail");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            db.sql_json(
                "select jsonb_agg(details order by (details->>'version')::int)\n        from public.audit_events where action='academy.brand_links.changed'"
            )
            .await?,
            json!([
                { "version": 1 },
                { "version": 2 },
                { "version": 3 },
                { "version": 4 },
            ])
        );
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='academy.branding.changed'")
                .await?,
            "4"
        );

        println!(
            "PASS {edition} public branding and legal/support links, trusted local admin, input validation, atomic White Label rollback and retry, revision conflicts, role withdrawal, defaults and licence grace"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_branding_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_branding_self_hosted") {
        return;
    }
    run_academy_branding_edition("customer-self-hosted")
        .await
        .expect("db_academy_branding_self_hosted failed");
}

#[tokio::test]
async fn db_academy_branding_managed() {
    if !qa::require_portal_test_mode("db_academy_branding_managed") {
        return;
    }
    run_academy_branding_edition("customer-managed")
        .await
        .expect("db_academy_branding_managed failed");
}
