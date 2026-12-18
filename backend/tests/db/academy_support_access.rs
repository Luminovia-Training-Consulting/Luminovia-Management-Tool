//! Ported from `scripts/academy-support-access-db-tests.mjs`.
//! Temporary support consent exercises the Academy request gate and persisted access evidence.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    academy::{
        AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
        PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
        prepare_academy_installation, sign_academy_licence,
    },
    contracts::assert_zod_schema,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn call_support_access(
    db: &TestDatabase,
    user: &str,
    action: &str,
    payload: &Value,
    prelude: &str,
) -> Result<Value, QaError> {
    assert_zod_schema(
        "academySupportRequest",
        &json!({ "p_action": action, "p_payload": payload }),
    )?;
    let raw = db
        .actor(
            user,
            &format!(
                "set local request.path='/rpc/academy_support_access';\n\
                 set local request.method='POST';\n\
                 {prelude}\n\
                 select public.require_portal_access();\n\
                 select public.academy_support_access({},{payload_lit}::jsonb);",
                q(action),
                payload_lit = q(&payload.to_string()),
            ),
        )
        .await?;
    let parsed: Value = serde_json::from_str(&raw)?;
    assert_zod_schema("academySupportReply", &parsed)?;
    Ok(parsed)
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_support_access", move |db| async move {
        let edition = edition_owned.as_str();
        let admin = random_uuid();
        let manager = random_uuid();
        let support = random_uuid();
        let outsider = random_uuid();
        let learner = random_uuid();
        let unconfirmed = random_uuid();
        let installation = random_uuid();

        let now = now_ms();
        let date = |days: i64| format_utc_millis(now + days * 86_400_000);
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: "ab".repeat(20),
            issued_at: date(-2)?,
            starts_at: date(-1)?,
            expires_at: date(7)?,
            grace_until: date(14)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 20,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 60,
            },
        };
        let keys = AcademyKeyPair::generate()?;
        let envelope = sign_academy_licence(&terms, &keys.signing_key)?;
        let expected = AcademyExpected::from(&terms);

        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: envelope.clone(),
                public_key: keys.verifying_key,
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
                public_key: keys.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                enabled: true,
                release_pdf_brand: None,
            },
        )
        .await?;

        let users = [&admin, &manager, &support, &outsider, &learner, &unconfirmed];
        let user_values = users
            .iter()
            .map(|user| {
                let email = format!("{user}@example.invalid");
                let confirmed = if *user == &unconfirmed {
                    "null"
                } else {
                    "now()"
                };
                format!("({},{},{confirmed})", q(user), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "-- The disposable SQL fixture has only the common Auth columns.\n\
             alter table auth.users add column if not exists banned_until timestamptz;\n\
             insert into auth.users(id,email,email_confirmed_at) values {user_values};\n\
             insert into public.user_roles(user_id,role) values ({},'admin'),({},'management'),({},'participant');",
            q(&admin),
            q(&manager),
            q(&learner),
        ))
        .await?;

        let first = random_uuid();
        let support_email = format!("{support}@example.invalid");
        let consent = json!({
            "id": first,
            "recipient_email": support_email,
            "scope": "installation",
            "purpose": "Review the verified release binding",
            "duration_minutes": 30,
        });

        let read = |user: &str, grant: &str| {
            let db = db.clone();
            let user = user.to_owned();
            let grant = grant.to_owned();
            async move { call_support_access(&db, &user, "read", &json!({ "id": grant }), "").await }
        };
        let audit = |user: &str, grant: &str| {
            let db = db.clone();
            let user = user.to_owned();
            let grant = grant.to_owned();
            async move { call_support_access(&db, &user, "audit", &json!({ "id": grant }), "").await }
        };

        assert_eq!(
            call_support_access(&db, &support, "list", &json!({}), "").await?["grants"],
            json!([])
        );
        assert_rejects_with(
            call_support_access(&db, &manager, "grant", &consent, "").await,
            "42501",
        );
        assert_rejects_with(
            call_support_access(
                &db,
                &admin,
                "grant",
                &json!({
                    "id": first,
                    "recipient_email": format!("{unconfirmed}@example.invalid"),
                    "scope": "installation",
                    "purpose": "Review the verified release binding",
                    "duration_minutes": 30,
                }),
                "",
            )
            .await,
            "22023",
        );
        assert_rejects_with(
            call_support_access(
                &db,
                &admin,
                "grant",
                &json!({
                    "id": first,
                    "recipient_email": format!("{learner}@example.invalid"),
                    "scope": "installation",
                    "purpose": "Review the verified release binding",
                    "duration_minutes": 30,
                }),
                "",
            )
            .await,
            "22023",
        );
        assert_rejects_with(read(&support, &first).await, "42501");
        assert_rejects_with(
            call_support_access(
                &db,
                &support,
                "list",
                &json!({}),
                "set local request.headers='{\"accept-profile\":\"private\"}';",
            )
            .await,
            "42501",
        );

        let receipt = call_support_access(&db, &admin, "grant", &consent, "").await?;
        let before = call_support_access(&db, &admin, "list", &json!({}), "").await?["grants"][0]
            .clone();
        assert_eq!(
            call_support_access(&db, &admin, "grant", &consent, "").await?,
            receipt
        );
        assert_eq!(
            call_support_access(&db, &admin, "list", &json!({}), "").await?["grants"][0]
                ["expires_at"],
            before["expires_at"]
        );
        assert_rejects_with(
            call_support_access(
                &db,
                &admin,
                "grant",
                &json!({
                    "id": first,
                    "recipient_email": support_email,
                    "scope": "installation",
                    "purpose": "Review the verified release binding",
                    "duration_minutes": 60,
                }),
                "",
            )
            .await,
            "PT409",
        );
        assert_rejects_with(read(&admin, &first).await, "42501");
        assert_rejects_with(read(&outsider, &first).await, "42501");
        assert_rejects_with(audit(&outsider, &first).await, "42501");

        let diagnostic = read(&support, &first).await?;
        assert_eq!(
            diagnostic["diagnostic"],
            json!({
                "scope": "installation",
                "edition": edition,
                "release": terms.release_commit,
                "licence": "active",
            })
        );
        assert_eq!(diagnostic["installation_id"], installation);
        assert_rejects_with(
            db.actor(
                &support,
                "set local request.path='/rpc/course_workspace'; set local request.method='POST';\n\
                 select public.require_portal_access();",
            )
            .await,
            "42501",
        );
        assert_rejects_with(
            db.actor(&support, "select * from private.academy_support_grants")
                .await,
            "42501",
        );
        assert_eq!(
            db.actor(&support, "select count(*) from public.course_runs")
                .await?,
            "0"
        );

        let stored = audit(&admin, &first).await?;
        let stored_events: Vec<(&str, &str)> = stored["events"]
            .as_array()
            .expect("events array")
            .iter()
            .map(|e| {
                (
                    e["kind"].as_str().expect("kind"),
                    e["actor_id"].as_str().expect("actor_id"),
                )
            })
            .collect();
        assert_eq!(
            stored_events,
            vec![("read", support.as_str()), ("granted", admin.as_str())]
        );

        assert_rejects_with(
            call_support_access(&db, &support, "revoke", &json!({ "id": first }), "").await,
            "42501",
        );
        call_support_access(&db, &admin, "revoke", &json!({ "id": first }), "").await?;
        call_support_access(&db, &admin, "revoke", &json!({ "id": first }), "").await?;
        assert_rejects_with(read(&support, &first).await, "42501");
        let revoked_count = audit(&admin, &first).await?["events"]
            .as_array()
            .expect("events array")
            .iter()
            .filter(|e| e["kind"] == "revoked")
            .count();
        assert_eq!(revoked_count, 1);

        let course = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values({},'Fictional Academy');\n\
             insert into public.course_templates(id,title) values({},'Private fictional title');\n\
             insert into public.course_runs(id,template_id,organisation_id,published)\n\
               values({},{},{},true);\n\
             insert into public.course_sessions(course_run_id,starts_at,ends_at)\n\
               values({},now()+interval '1 hour',now()+interval '2 hours');",
            q(&organisation),
            q(&template),
            q(&course),
            q(&template),
            q(&organisation),
            q(&course),
        ))
        .await?;

        let scoped_id = random_uuid();
        let scoped = json!({
            "id": scoped_id,
            "recipient_email": support_email,
            "scope": "course",
            "purpose": "Review the verified release binding",
            "duration_minutes": 30,
            "course_id": course,
        });
        call_support_access(&db, &admin, "grant", &scoped, "").await?;
        assert_eq!(
            read(&support, &scoped_id).await?["diagnostic"],
            json!({
                "scope": "course",
                "course_id": course,
                "published": true,
                "session_count": 1,
            })
        );
        assert_eq!(
            call_support_access(&db, &outsider, "list", &json!({}), "").await?["grants"],
            json!([])
        );
        let visible = call_support_access(&db, &support, "list", &json!({}), "").await?;
        assert_eq!(visible["can_manage"], false);
        assert_eq!(visible["can_read"], true);
        let visible_ids: HashSet<String> = visible["grants"]
            .as_array()
            .expect("grants array")
            .iter()
            .map(|g| g["id"].as_str().expect("grant id").to_owned())
            .collect();
        assert_eq!(visible_ids, HashSet::from([first, scoped_id.clone()]));

        db.sql(&format!(
            "update private.academy_support_grants\n\
             set granted_at=statement_timestamp()-interval '31 minutes',\n\
             expires_at=statement_timestamp()-interval '1 minute' where id={};",
            q(&scoped_id),
        ))
        .await?;
        assert_rejects_with(read(&support, &scoped_id).await, "42501");
        let expired_before = audit(&admin, &scoped_id).await?["events"]
            .as_array()
            .expect("events array")
            .iter()
            .filter(|e| e["kind"] == "expired")
            .count();
        assert_eq!(expired_before, 1);
        call_support_access(&db, &admin, "revoke", &json!({ "id": scoped_id }), "").await?;
        let expired_after = audit(&admin, &scoped_id).await?["events"]
            .as_array()
            .expect("events array")
            .iter()
            .filter(|e| e["kind"] == "expired")
            .count();
        assert_eq!(expired_after, 1);

        let fenced_id = random_uuid();
        let fenced = json!({
            "id": fenced_id,
            "recipient_email": support_email,
            "scope": "installation",
            "purpose": "Review the verified release binding",
            "duration_minutes": 30,
        });
        call_support_access(&db, &admin, "grant", &fenced, "").await?;
        db.sql(&format!(
            "update public.profiles set active=false where id={};",
            q(&support)
        ))
        .await?;
        assert_rejects_with(read(&support, &fenced_id).await, "42501");
        db.sql(&format!(
            "update public.profiles set active=true where id={};",
            q(&support)
        ))
        .await?;
        db.sql(&format!(
            "update auth.users set banned_until=now()+interval '1 day' where id={};",
            q(&support)
        ))
        .await?;
        assert_rejects_with(read(&support, &fenced_id).await, "42501");
        db.sql(&format!(
            "update auth.users set banned_until=null where id={};",
            q(&support)
        ))
        .await?;

        configure_academy_course_access(
            &db,
            &AcademyCourseAccessOptions {
                envelope,
                public_key: keys.verifying_key,
                expected,
                now_ms: Some(now),
                enabled: false,
                release_pdf_brand: None,
            },
        )
        .await?;
        assert_eq!(
            call_support_access(&db, &support, "list", &json!({}), "").await?["can_read"],
            false
        );
        assert_rejects_with(read(&support, &fenced_id).await, "42501");
        let fresh_id = random_uuid();
        assert_rejects_with(
            call_support_access(
                &db,
                &admin,
                "grant",
                &json!({
                    "id": fresh_id,
                    "recipient_email": support_email,
                    "scope": "installation",
                    "purpose": "Review the verified release binding",
                    "duration_minutes": 30,
                }),
                "",
            )
            .await,
            "42501",
        );
        call_support_access(&db, &admin, "revoke", &json!({ "id": fenced_id }), "").await?;

        println!(
            "PASS {edition}: named consent, exact scope, idempotency, current account and licence, expiry/revocation, audited reads and private data denial"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_support_access() {
    if !qa::require_portal_test_mode("db_academy_support_access") {
        return;
    }
    for edition in ["customer-managed", "customer-self-hosted"] {
        run_edition(edition)
            .await
            .expect("db_academy_support_access failed");
    }
}

#[tokio::test]
async fn db_academy_support_internal() {
    if !qa::require_portal_test_mode("db_academy_support_internal") {
        return;
    }
    with_default_test_database("academy_support_internal", |db| async move {
        let admin = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({},'admin@example.invalid',now());\n\
             insert into public.user_roles(user_id,role) values({},'admin');",
            q(&admin),
            q(&admin),
        ))
        .await?;
        assert_rejects_with(
            db.actor(&admin, "select public.academy_support_access('list','{}')")
                .await,
            "42501",
        );
        println!("PASS internal installation denies dedicated support access");
        Ok(())
    })
    .await
    .expect("db_academy_support_internal failed");
}
