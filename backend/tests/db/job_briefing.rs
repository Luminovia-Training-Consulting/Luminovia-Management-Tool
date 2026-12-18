//! Ported from `scripts/job-briefing-db-tests.mjs`.
//! Real isolated PostgreSQL checks for job references, selectively released
//! contacts, versioned edits and retries. Native Auth/HTTP is verified separately.

use std::future::Future;
use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{QaError, random_uuid};

const ADMIN: &str = "bd100000-0000-4000-8000-000000000001";
const MANAGER: &str = "bd100000-0000-4000-8000-000000000002";
const TEACHER: &str = "bd100000-0000-4000-8000-000000000003";
const PEER: &str = "bd100000-0000-4000-8000-000000000004";
const LEARNER: &str = "bd100000-0000-4000-8000-000000000005";
const CLIENT: &str = "bd100000-0000-4000-8000-000000000006";
const GUEST: &str = "bd100000-0000-4000-8000-000000000007";

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

async fn create_job(db: &TestDatabase, day: &mut i64, status: &str) -> Result<String, QaError> {
    let base_date = jiff::civil::date(2051, 1, 1)
        .checked_add(jiff::Span::new().days(*day - 1))
        .map_err(|e| QaError::new(format!("date overflow: {e}")))?;
    let starts_at = format!("{base_date}T08:00:00.000Z");
    let ends_at = format!("{base_date}T09:00:00.000Z");
    let payload = json!({
        "title": "Fictional optional job briefing",
        "customer_name": "Fictional briefing organisation",
        "delivery_type": "online",
        "status": status,
        "amount": 100,
        "total_amount": 100,
        "currency": "EUR",
        "rate_unit": "fixed_total",
        "terms": "Immutable original briefing-fixture terms",
        "requires_contract": false,
        "sessions": [
            {
                "starts_at": starts_at,
                "ends_at": ends_at,
            }
        ],
    });
    *day += 2;
    db.actor_with_aal(
        ADMIN,
        "aal1",
        &format!(
            "select public.create_job({}::jsonb)",
            q(&payload.to_string())
        ),
    )
    .await
}

async fn get_briefing(
    db: &TestDatabase,
    job: &str,
    who: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, aal, &format!("select public.job_briefing({})", q(job)))
        .await?;
    let parsed: Value = serde_json::from_str(&raw)?;
    ContractValidator::portal().validate_rpc_response("job_briefing", 200, &parsed)?;
    Ok(parsed)
}

async fn save_briefing(
    db: &TestDatabase,
    job: &str,
    values: &Value,
    version: Option<i64>,
    key: Option<&str>,
    who: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let version_sql = match version {
        Some(v) => v.to_string(),
        None => "null".to_owned(),
    };
    let key_sql = match key {
        Some(k) => q(k),
        None => "null".to_owned(),
    };
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!(
                "select public.save_job_briefing({},{version_sql},{key_sql},{}::jsonb)",
                q(job),
                q(&values.to_string()),
            ),
        )
        .await?;
    let parsed: Value = serde_json::from_str(&raw)?;
    ContractValidator::portal().validate_rpc_response("save_job_briefing", 200, &parsed)?;
    Ok(parsed)
}

async fn save_briefing_default(
    db: &TestDatabase,
    job: &str,
    values: &Value,
) -> Result<Value, QaError> {
    let key = random_uuid();
    save_briefing(db, job, values, Some(0), Some(&key), ADMIN, "aal1").await
}

fn with_override(base: &Value, key: &str, val: Value) -> Value {
    let mut obj = base.as_object().expect("base object").clone();
    obj.insert(key.to_owned(), val);
    Value::Object(obj)
}

#[tokio::test]
async fn db_job_briefing() {
    if !qa::require_portal_test_mode("db_job_briefing") {
        return;
    }

    with_default_test_database("job_briefing", |db: Arc<TestDatabase>| async move {
        let actors = [
            (ADMIN, "admin"),
            (MANAGER, "management"),
            (TEACHER, "lecturer"),
            (PEER, "lecturer"),
            (LEARNER, "participant"),
            (CLIENT, "client"),
            (GUEST, "guest"),
        ];
        let users_values = actors
            .iter()
            .map(|(id, role)| {
                let email = format!("briefing-{role}-{id}@example.invalid");
                format!("({},{})", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = actors
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email) values {users_values};\
             insert into public.user_roles(user_id,role) values {roles_values};"
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[TEACHER, PEER], true).await?;

        let mut day = 1_i64;
        let mut checks = 0_usize;

        let payload = json!({
            "reference_url": "https://briefing.example.invalid/original?topic=network#details",
            "reference_label": "Original fictional specification",
            "reference_description": "According to the linked fictional specification.\n<script>literal authored example</script>",
            "contact_name": "Fictional Coordinator",
            "contact_email": "coordinator@example.invalid",
            "contact_phone": "+49 (0) 40 123-456",
            "contact_description": "Fictional scheduling contact only.",
            "contact_visibility": "after_claim",
        });

        {
            let job = create_job(&db, &mut day, "published").await?;
            let draft = create_job(&db, &mut day, "draft").await?;
            check(
                "Empty existing jobs keep optional defaults; unrelated client/learner/guest/anonymous and draft peers are denied",
                &mut checks,
                || async {
                    let defaults = get_briefing(&db, &job, TEACHER, "aal1").await?;
                    assert_eq!(defaults["version"], 0);
                    assert_eq!(defaults["reference_url"], "");
                    assert_eq!(defaults["has_contact"], false);
                    assert_eq!(defaults["contact_visible"], false);
                    assert_eq!(defaults["contact_visibility"], "after_claim");
                    assert_eq!(defaults["can_edit"], false);
                    for who in [LEARNER, CLIENT, GUEST] {
                        let err = get_briefing(&db, &job, who, "aal1")
                            .await
                            .expect_err("expected 42501 denial");
                        assert!(err.matches("42501"), "{err}");
                    }
                    let err = get_briefing(&db, &draft, PEER, "aal1")
                        .await
                        .expect_err("expected 42501 for draft peer");
                    assert!(err.matches("42501"), "{err}");
                    let err = db
                        .sql(&format!("set role anon;select public.job_briefing({});", q(&job)))
                        .await
                        .expect_err("expected 42501 for anon");
                    assert!(err.matches("42501"), "{err}");
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            let auth_job_1 = create_job(&db, &mut day, "published").await?;
            let auth_job_2 = create_job(&db, &mut day, "published").await?;
            check(
                "Only active current job managers with permission save; forged fields and malformed versions fail without rows",
                &mut checks,
                || async {
                    for (who, authorized_job) in [(ADMIN, &auth_job_1), (MANAGER, &auth_job_2)] {
                        let key = random_uuid();
                        let authorized = save_briefing(
                            &db,
                            authorized_job,
                            &payload,
                            Some(0),
                            Some(&key),
                            who,
                            "aal1",
                        )
                        .await?;
                        assert_eq!(authorized["version"], 1);
                        assert_eq!(authorized["can_manage"], true);
                    }
                    for who in [TEACHER, PEER, LEARNER, CLIENT, GUEST] {
                        let key = random_uuid();
                        let err = save_briefing(
                            &db,
                            &job,
                            &payload,
                            Some(0),
                            Some(&key),
                            who,
                            "aal1",
                        )
                        .await
                        .expect_err("expected 42501");
                        assert!(err.matches("42501"), "{err}");
                    }
                    for who in [TEACHER, LEARNER, CLIENT, GUEST] {
                        let key = random_uuid();
                        let err = save_briefing(
                            &db,
                            &job,
                            &payload,
                            Some(0),
                            Some(&key),
                            who,
                            "aal1",
                        )
                        .await
                        .expect_err("expected 42501");
                        assert!(err.matches("42501"), "{err}");
                    }
                    for (k, v) in [
                        ("user_id", json!(ADMIN)),
                        ("organisation_id", json!(random_uuid())),
                        ("can_edit", json!(true)),
                        ("version", json!(7)),
                        ("contact_visibility", Value::Null),
                        ("contact_name", json!(42)),
                    ] {
                        let err = save_briefing_default(&db, &job, &with_override(&payload, k, v))
                            .await
                            .expect_err("expected 22023");
                        assert!(err.matches("22023"), "{err}");
                    }
                    let k1 = random_uuid();
                    let err = save_briefing(&db, &job, &payload, None, Some(&k1), ADMIN, "aal1")
                        .await
                        .expect_err("expected 22023 for null version");
                    assert!(err.matches("22023"), "{err}");
                    let k2 = random_uuid();
                    let err =
                        save_briefing(&db, &job, &payload, Some(-1), Some(&k2), ADMIN, "aal1")
                            .await
                            .expect_err("expected 22023 for negative version");
                    assert!(err.matches("22023"), "{err}");
                    let err = save_briefing(&db, &job, &payload, Some(0), None, ADMIN, "aal1")
                        .await
                        .expect_err("expected 22023 for null key");
                    assert!(err.matches("22023"), "{err}");
                    for malformed in [Value::Null, json!([]), json!("not an object")] {
                        let err = save_briefing_default(&db, &job, &malformed)
                            .await
                            .expect_err("expected 22023 for malformed payload");
                        assert!(err.matches("22023"), "{err}");
                    }
                    let err = save_briefing_default(
                        &db,
                        &job,
                        &json!({ "contact_name": " ".repeat(121) }),
                    )
                    .await
                    .expect_err("expected 22023 for oversized contact_name");
                    assert!(err.matches("22023"), "{err}");
                    assert_eq!(get_briefing(&db, &job, ADMIN, "aal1").await?["version"], 0);
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            check(
                "Authorized managers and assigned lecturers see scoped contacts while peers do not",
                &mut checks,
                || async {
                    let saved = save_briefing_default(&db, &job, &payload).await?;
                    assert_eq!(saved["version"], 1);
                    assert_eq!(saved["can_manage"], true);
                    assert_eq!(saved["can_edit"], true);
                    assert_eq!(saved["contact_email"], payload["contact_email"]);

                    let peer_view = get_briefing(&db, &job, PEER, "aal1").await?;
                    assert_eq!(peer_view["reference_url"], "");
                    assert_eq!(peer_view["reference_description"], "");
                    assert_eq!(peer_view["has_contact"], false);
                    assert_eq!(peer_view["contact_visible"], false);
                    for key in [
                        "contact_name",
                        "contact_email",
                        "contact_phone",
                        "contact_description",
                    ] {
                        assert_eq!(peer_view[key], "");
                    }
                    let password_only = get_briefing(&db, &job, ADMIN, "aal1").await?;
                    assert_eq!(password_only["can_manage"], true);
                    assert_eq!(password_only["contact_visible"], true);
                    assert_eq!(password_only["contact_email"], payload["contact_email"]);

                    let raw = db
                        .actor_with_aal(
                            PEER,
                            "aal1",
                            &format!("select to_jsonb(j) from public.jobs j where id={}", q(&job)),
                        )
                        .await?;
                    assert!(!raw.contains("coordinator@example.invalid"));
                    assert!(!raw.contains(payload["reference_url"].as_str().expect("url")));
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            check(
                "The installation policy masks offer-viewer contacts and clearing works without importing internal notes",
                &mut checks,
                || async {
                    let released = with_override(&payload, "contact_visibility", json!("offer_viewers"));
                    save_briefing_default(&db, &job, &released).await?;
                    let peer_view = get_briefing(&db, &job, PEER, "aal1").await?;
                    assert_eq!(peer_view["contact_visible"], false);
                    assert_eq!(peer_view["contact_name"], "");
                    assert_eq!(peer_view["contact_email"], "");
                    assert_eq!(
                        get_briefing(&db, &job, TEACHER, "aal1").await?["contact_description"],
                        ""
                    );
                    assert_eq!(
                        get_briefing(&db, &job, ADMIN, "aal1").await?["contact_description"],
                        payload["contact_description"]
                    );
                    let clear_key = random_uuid();
                    save_briefing(&db, &job, &json!({}), Some(1), Some(&clear_key), ADMIN, "aal1")
                        .await?;
                    let cleared = get_briefing(&db, &job, PEER, "aal1").await?;
                    assert_eq!(cleared["version"], 2);
                    assert_eq!(cleared["has_contact"], false);
                    assert_eq!(cleared["reference_description"], "");
                    assert_eq!(
                        db.sql("select count(*) from public.organisation_contacts")
                            .await?,
                        "0"
                    );
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            check(
                "Safe duplication creates a new unshared briefing instead of copying personal contact data",
                &mut checks,
                || async {
                    save_briefing_default(&db, &job, &payload).await?;
                    let state = db
                        .actor_json(ADMIN, &format!("select public.job_lifecycle({})", q(&job)))
                        .await?;
                    let state_version = state["version"].as_i64().expect("lifecycle version");
                    let copy = db
                        .actor_with_aal(
                            ADMIN,
                            "aal1",
                            &format!(
                                "select public.manage_job_offer({},'duplicate',{state_version},{},'{{\"title\":\"Fictional separately reviewed copy\"}}'::jsonb)",
                                q(&job),
                                q(&random_uuid()),
                            ),
                        )
                        .await?;
                    assert_ne!(copy, job);
                    let copied = get_briefing(&db, &copy, ADMIN, "aal1").await?;
                    assert_eq!(copied["version"], 0);
                    assert_eq!(copied["has_contact"], false);
                    assert_eq!(copied["reference_url"], "");
                    assert_eq!(
                        get_briefing(&db, &job, ADMIN, "aal1").await?["contact_email"],
                        payload["contact_email"]
                    );
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            check(
                "URLs reject executable schemes, credentials, control characters and invalid ports; optional bounds are strict",
                &mut checks,
                || async {
                    for url in [
                        "javascript:alert(1)",
                        "data:text/html,test",
                        "//example.invalid",
                        "https:///bad",
                        "https://u:p@example.invalid/path",
                        "https://example.invalid/a b",
                        "https://example.invalid/a\nb",
                        "https://example.invalid:65536",
                        "https://example.invalid:0",
                        "https://[:::]/brief",
                        "https://[1:2:3:4:5:6:7]/brief",
                        "https://[1:2:3:4:5:6:7:8:9]/brief",
                        "https://[::1/64]/brief",
                        "https://example.invalid/a\\b",
                        "https://example.invalid/a\u{00a0}b",
                        "https://example.invalid/a\u{feff}b",
                        "https://999.999.999.999/brief",
                        "https://256.0.0.1/brief",
                        "https://1.2.3.09/brief",
                        "https://example.123/brief",
                        "https://example.0x12/brief",
                        "https://example.0x/brief",
                        "https://0x100000000/brief",
                        "https://münchen.example.invalid/brief",
                    ] {
                        let err = save_briefing_default(
                            &db,
                            &job,
                            &with_override(&payload, "reference_url", json!(url)),
                        )
                        .await
                        .expect_err("expected 22023 for invalid URL");
                        assert!(err.matches("22023"), "{url}: {err}");
                    }
                    for (k, v) in [
                        ("reference_url", json!("x".repeat(2049))),
                        ("reference_label", json!("x".repeat(121))),
                        ("reference_description", json!("x".repeat(4001))),
                        ("contact_name", json!("x".repeat(121))),
                        (
                            "contact_email",
                            json!("bad@example.invalid\nBcc:evil@example.invalid"),
                        ),
                        ("contact_email", json!("invalid")),
                        ("contact_email", json!("person\u{00a0}name@example.invalid")),
                        ("contact_email", json!("person\u{feff}name@example.invalid")),
                        ("contact_email", json!("x".repeat(255))),
                        ("contact_phone", json!("123\r\n456")),
                        ("contact_phone", json!("1".repeat(51))),
                        ("contact_description", json!("x".repeat(2001))),
                        ("contact_visibility", json!("public")),
                    ] {
                        let err = save_briefing_default(&db, &job, &with_override(&payload, k, v))
                            .await
                            .expect_err("expected 22023 for invalid field");
                        assert!(err.matches("22023"), "{k}: {err}");
                    }
                    assert_eq!(get_briefing(&db, &job, ADMIN, "aal1").await?["version"], 0);

                    let mut version = 0_i64;
                    for reference_url in [
                        "http://[::1]:8443/reference",
                        "https://[2001:db8::1]/reference",
                        "http://127.0.0.1:8080/reference",
                        "https://xn--mnchen-3ya.example.invalid/reference",
                        "https://example.invalid/a%20b",
                    ] {
                        let key = random_uuid();
                        let saved = save_briefing(
                            &db,
                            &job,
                            &with_override(&payload, "reference_url", json!(reference_url)),
                            Some(version),
                            Some(&key),
                            ADMIN,
                            "aal1",
                        )
                        .await?;
                        version += 1;
                        assert_eq!(saved["reference_url"], reference_url);
                        let saved_url = saved["reference_url"].as_str().expect("reference_url");
                        reqwest::Url::parse(saved_url).expect("valid URL");
                        assert_eq!(
                            get_briefing(&db, &job, ADMIN, "aal1").await?["reference_url"],
                            reference_url
                        );
                    }

                    // PostgreSQL counts Unicode characters, including supplementary code
                    // points, rather than the UTF-16 units used by HTML input maxlength.
                    let contact_name = "😀".repeat(120);
                    let reference_description = "😀".repeat(4000);
                    let mut unicode = payload.as_object().expect("payload object").clone();
                    unicode.insert("contact_name".to_owned(), json!(contact_name));
                    unicode.insert(
                        "reference_description".to_owned(),
                        json!(reference_description),
                    );
                    let unicode_val = Value::Object(unicode);

                    let key_u = random_uuid();
                    let stored_unicode = save_briefing(
                        &db,
                        &job,
                        &unicode_val,
                        Some(version),
                        Some(&key_u),
                        ADMIN,
                        "aal1",
                    )
                    .await?;
                    assert_eq!(stored_unicode["contact_name"], contact_name);
                    assert_eq!(
                        stored_unicode["reference_description"],
                        reference_description
                    );

                    let name_b64 = STANDARD.encode(contact_name.as_bytes());
                    let desc_b64 = STANDARD.encode(reference_description.as_bytes());
                    let exact_unicode = db
                        .actor_json(
                            ADMIN,
                            &format!(
                                "with saved as (select public.job_briefing({}) as value)
           select jsonb_build_object(
             'name_characters', char_length(value->>'contact_name'),
             'name_bytes', octet_length(value->>'contact_name'),
             'name_exact', convert_to(value->>'contact_name','UTF8')=decode({},'base64'),
             'description_characters', char_length(value->>'reference_description'),
             'description_bytes', octet_length(value->>'reference_description'),
             'description_exact', convert_to(value->>'reference_description','UTF8')=decode({},'base64')
           ) from saved",
                                q(&job),
                                q(&name_b64),
                                q(&desc_b64),
                            ),
                        )
                        .await?;
                    assert_eq!(
                        exact_unicode,
                        json!({
                            "name_characters": 120,
                            "name_bytes": 480,
                            "name_exact": true,
                            "description_characters": 4000,
                            "description_bytes": 16000,
                            "description_exact": true,
                        })
                    );

                    let too_long_name = format!("{contact_name}😀");
                    let key_over = random_uuid();
                    let err = save_briefing(
                        &db,
                        &job,
                        &with_override(&unicode_val, "contact_name", json!(too_long_name)),
                        Some(version + 1),
                        Some(&key_over),
                        ADMIN,
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023 for 121 Unicode chars");
                    assert!(err.matches("22023"), "{err}");
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            let other = create_job(&db, &mut day, "published").await?;
            check(
                "Same-key concurrent retries save exactly once; changed job, version or payload cannot reuse an identity",
                &mut checks,
                || async {
                    let key = random_uuid();
                    let (r1, r2) = tokio::join!(
                        save_briefing(&db, &job, &payload, Some(0), Some(&key), ADMIN, "aal1"),
                        save_briefing(&db, &job, &payload, Some(0), Some(&key), ADMIN, "aal1"),
                    );
                    assert_eq!(r1?["version"], 1);
                    assert_eq!(r2?["version"], 1);
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.audit_events where resource_id={} and action='job.briefing.saved'",
                            q(&job),
                        ))
                        .await?,
                        "1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from private.job_briefing_requests where job_id={}",
                            q(&job),
                        ))
                        .await?,
                        "1"
                    );
                    let err = save_briefing(
                        &db,
                        &job,
                        &with_override(&payload, "reference_label", json!("Changed")),
                        Some(0),
                        Some(&key),
                        ADMIN,
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023 for changed payload");
                    assert!(err.matches("22023"), "{err}");

                    let err =
                        save_briefing(&db, &other, &payload, Some(0), Some(&key), ADMIN, "aal1")
                            .await
                            .expect_err("expected 22023 for changed job");
                    assert!(err.matches("22023"), "{err}");

                    let err =
                        save_briefing(&db, &job, &payload, Some(1), Some(&key), ADMIN, "aal1")
                            .await
                            .expect_err("expected 22023 for changed version");
                    assert!(err.matches("22023"), "{err}");

                    let err = save_briefing_default(&db, &job, &payload)
                        .await
                        .expect_err("expected 40001 for stale version");
                    assert!(err.matches("40001"), "{err}");

                    let newer_key = random_uuid();
                    save_briefing(
                        &db,
                        &job,
                        &with_override(&payload, "reference_label", json!("Newer current reference")),
                        Some(1),
                        Some(&newer_key),
                        ADMIN,
                        "aal1",
                    )
                    .await?;
                    let old_retry =
                        save_briefing(&db, &job, &payload, Some(0), Some(&key), ADMIN, "aal1")
                            .await?;
                    assert_eq!(old_retry["version"], 2);
                    assert_eq!(old_retry["reference_label"], "Newer current reference");
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.audit_events where resource_id={} and action='job.briefing.saved'",
                            q(&job),
                        ))
                        .await?,
                        "2"
                    );
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            check(
                "Two managers saving the same reviewed version produce one success and one conflict",
                &mut checks,
                || async {
                    save_briefing_default(&db, &job, &payload).await?;
                    let k1 = random_uuid();
                    let k2 = random_uuid();
                    let p1 = with_override(&payload, "reference_label", json!("Admin candidate"));
                    let p2 = with_override(&payload, "reference_label", json!("Manager candidate"));
                    let (r1, r2) = tokio::join!(
                        save_briefing(&db, &job, &p1, Some(1), Some(&k1), ADMIN, "aal1"),
                        save_briefing(&db, &job, &p2, Some(1), Some(&k2), MANAGER, "aal1"),
                    );
                    let results = [r1, r2];
                    assert_eq!(results.iter().filter(|x| x.is_ok()).count(), 1);
                    assert_eq!(
                        results
                            .iter()
                            .filter(|x| matches!(x, Err(e) if e.matches("40001")))
                            .count(),
                        1
                    );
                    assert_eq!(get_briefing(&db, &job, ADMIN, "aal1").await?["version"], 2);
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            check(
                "A real confirmed claim releases its own contact; cancellation removes it without repricing accepted history",
                &mut checks,
                || async {
                    let company = random_uuid();
                    let template = random_uuid();
                    let run = random_uuid();
                    db.sql(&format!(
                        "insert into public.organisations(id,name) values({},'Fictional scoped company');
                insert into public.course_templates(id,title) values({},'Fictional scoped course');
                insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
                update public.jobs set course_run_id={} where id={};",
                        q(&company),
                        q(&template),
                        q(&run),
                        q(&template),
                        q(&company),
                        q(&run),
                        q(&job),
                    ))
                    .await?;
                    save_briefing_default(&db, &job, &payload).await?;
                    let quote = db
                        .actor_with_aal(
                            TEACHER,
                            "aal1",
                            &format!(
                                "select item->>'terms_version' from jsonb_array_elements(public.job_offers()) item where item->>'id'={}",
                                q(&job),
                            ),
                        )
                        .await?;
                    let claim = db
                        .actor_json(
                            TEACHER,
                            &format!(
                                "select public.claim_job({},{},{quote})",
                                q(&job),
                                q(&random_uuid()),
                            ),
                        )
                        .await?;
                    assert_eq!(claim["status"], "confirmed");
                    assert_eq!(
                        get_briefing(&db, &job, TEACHER, "aal1").await?["contact_email"],
                        ""
                    );
                    db.actor(
                        ADMIN,
                        "select public.save_assignment_customer_settings('on_confirmation',168,0)",
                    )
                    .await?;
                    let visibility_call = |mode: &str, revision: i64| {
                        format!(
                            "select public.save_organisation_assignment_customer_settings({},{},168,{revision})",
                            q(&company),
                            q(mode),
                        )
                    };
                    let default_policy = db
                        .actor_json(
                            ADMIN,
                            &format!(
                                "select public.organisation_assignment_customer_settings({})",
                                q(&company),
                            ),
                        )
                        .await?;
                    assert_eq!(default_policy["mode"], "inherit");
                    assert_eq!(default_policy["revision"], 0);

                    let err = db
                        .actor(TEACHER, &visibility_call("on_confirmation", 0))
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    db.actor(ADMIN, &visibility_call("management_only", 0))
                        .await?;
                    assert_eq!(
                        get_briefing(&db, &job, TEACHER, "aal1").await?["contact_email"],
                        ""
                    );
                    let err = db
                        .actor(ADMIN, &visibility_call("inherit", 0))
                        .await
                        .expect_err("expected 40001");
                    assert!(err.matches("40001"), "{err}");
                    db.actor(ADMIN, &visibility_call("inherit", 1)).await?;

                    assert_eq!(
                        get_briefing(&db, &job, TEACHER, "aal1").await?["contact_email"],
                        payload["contact_email"]
                    );

                    db.sql(&format!(
                        "delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'guest');",
                        q(TEACHER),
                        q(TEACHER),
                    ))
                    .await?;
                    let err = get_briefing(&db, &job, TEACHER, "aal1")
                        .await
                        .expect_err("expected 42501 for guest");
                    assert!(err.matches("42501"), "{err}");

                    db.sql(&format!(
                        "delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'lecturer');",
                        q(TEACHER),
                        q(TEACHER),
                    ))
                    .await?;

                    let claim_id = claim["claim_id"].as_str().expect("claim_id");
                    let before = db
                        .sql(&format!(
                            "select to_jsonb(c) from public.job_claims c where id={}",
                            q(claim_id),
                        ))
                        .await?;
                    let replace_key = random_uuid();
                    save_briefing(
                        &db,
                        &job,
                        &with_override(
                            &payload,
                            "contact_email",
                            json!("replacement@example.invalid"),
                        ),
                        Some(1),
                        Some(&replace_key),
                        ADMIN,
                        "aal1",
                    )
                    .await?;
                    assert_eq!(
                        get_briefing(&db, &job, TEACHER, "aal1").await?["contact_email"],
                        "replacement@example.invalid"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select to_jsonb(c) from public.job_claims c where id={}",
                            q(claim_id),
                        ))
                        .await?,
                        before
                    );
                    db.actor_with_aal(
                        TEACHER,
                        "aal1",
                        &format!(
                            "select public.cancel_job_assignment({},'Fictional schedule cancellation',{})",
                            q(claim_id),
                            q(&random_uuid()),
                        ),
                    )
                    .await?;
                    let cancelled = get_briefing(&db, &job, TEACHER, "aal1").await?;
                    assert_eq!(cancelled["contact_visible"], false);
                    assert_eq!(cancelled["contact_email"], "");
                    assert_eq!(cancelled["reference_url"], "");
                    db.actor(
                        ADMIN,
                        "select public.save_assignment_customer_settings('scheduled',168,1)",
                    )
                    .await?;
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            check(
                "Current role removal and suspension revoke existing actor reads, writes and saved-operation retries",
                &mut checks,
                || async {
                    let key = random_uuid();
                    save_briefing(&db, &job, &payload, Some(0), Some(&key), ADMIN, "aal1").await?;
                    db.sql(&format!(
                        "delete from public.user_roles where user_id={};",
                        q(PEER),
                    ))
                    .await?;
                    let err = get_briefing(&db, &job, PEER, "aal1")
                        .await
                        .expect_err("expected 42501 after role removal");
                    assert!(err.matches("42501"), "{err}");

                    db.sql(&format!(
                        "insert into public.user_roles(user_id,role) values({},'lecturer');update public.profiles set active=false where id={};",
                        q(PEER),
                        q(MANAGER),
                    ))
                    .await?;
                    let err = get_briefing(&db, &job, MANAGER, "aal1")
                        .await
                        .expect_err("expected 42501 for suspended manager read");
                    assert!(err.matches("42501"), "{err}");
                    let mgr_key = random_uuid();
                    let err = save_briefing(
                        &db,
                        &job,
                        &payload,
                        Some(1),
                        Some(&mgr_key),
                        MANAGER,
                        "aal1",
                    )
                    .await
                    .expect_err("expected 42501 for suspended manager save");
                    assert!(err.matches("42501"), "{err}");

                    db.sql(&format!(
                        "update public.profiles set active=false where id={};",
                        q(ADMIN),
                    ))
                    .await?;
                    let err = save_briefing(&db, &job, &payload, Some(0), Some(&key), ADMIN, "aal1")
                        .await
                        .expect_err("expected 42501 for suspended admin retry");
                    assert!(err.matches("42501"), "{err}");

                    db.sql(&format!(
                        "update public.profiles set active=true where id in({},{});",
                        q(ADMIN),
                        q(MANAGER),
                    ))
                    .await?;
                    Ok(())
                },
            )
            .await?;
        }

        {
            let job = create_job(&db, &mut day, "published").await?;
            check(
                "Archiving closes edits, permits authorized history and exact old retries, and audit contains flags only",
                &mut checks,
                || async {
                    let key = random_uuid();
                    save_briefing(&db, &job, &payload, Some(0), Some(&key), ADMIN, "aal1").await?;
                    db.sql(&format!(
                        "update public.jobs set status='archived' where id={};",
                        q(&job),
                    ))
                    .await?;
                    let archived = get_briefing(&db, &job, ADMIN, "aal1").await?;
                    assert_eq!(archived["can_manage"], true);
                    assert_eq!(archived["can_edit"], false);

                    let k1 = random_uuid();
                    let err = save_briefing(&db, &job, &payload, Some(1), Some(&k1), ADMIN, "aal1")
                        .await
                        .expect_err("expected 22023 on archived job edit");
                    assert!(err.matches("22023"), "{err}");

                    let retry =
                        save_briefing(&db, &job, &payload, Some(0), Some(&key), ADMIN, "aal1")
                            .await?;
                    assert_eq!(retry["version"], 1);

                    let audit = db
                        .sql_json(&format!(
                            "select details from public.audit_events where resource_id={} and action='job.briefing.saved'",
                            q(&job),
                        ))
                        .await?;
                    let mut keys: Vec<&str> = audit
                        .as_object()
                        .expect("audit details object")
                        .keys()
                        .map(String::as_str)
                        .collect();
                    keys.sort_unstable();
                    assert_eq!(
                        keys,
                        vec![
                            "contact_visibility",
                            "has_contact",
                            "has_reference",
                            "version",
                        ]
                    );
                    let audit_str = audit.to_string();
                    assert!(!audit_str.contains(payload["contact_name"].as_str().expect("name")));
                    assert!(!audit_str.contains(payload["reference_url"].as_str().expect("url")));
                    Ok(())
                },
            )
            .await?;
        }

        {
            let draft_job = create_job(&db, &mut day, "draft").await?;
            check(
                "Private rows and retry payloads enforce RLS and no direct grants; own job deletion cleans both tables",
                &mut checks,
                || async {
                    for table in ["job_briefings", "job_briefing_requests"] {
                        let priv_table = format!("private.{table}");
                        assert_eq!(
                            db.sql(&format!(
                                "select relrowsecurity from pg_class where oid={}::regclass",
                                q(&priv_table),
                            ))
                            .await?,
                            "t"
                        );
                        for role in ["anon", "authenticated"] {
                            for right in ["SELECT", "INSERT", "UPDATE", "DELETE"] {
                                assert_eq!(
                                    db.sql(&format!(
                                        "select has_table_privilege({},{},{})",
                                        q(role),
                                        q(&priv_table),
                                        q(right),
                                    ))
                                    .await?,
                                    "f"
                                );
                            }
                        }
                        let err = db
                            .actor_with_aal(ADMIN, "aal1", &format!("select * from private.{table}"))
                            .await
                            .expect_err("expected 42501 on direct private table read");
                        assert!(err.matches("42501"), "{err}");
                    }
                    for signature in [
                        "public.job_briefing(uuid)",
                        "private.job_briefing(uuid)",
                        "public.save_job_briefing(uuid,integer,uuid,jsonb)",
                        "private.save_job_briefing(uuid,integer,uuid,jsonb)",
                    ] {
                        assert_eq!(
                            db.sql(&format!(
                                "select has_function_privilege('anon',{},'EXECUTE')",
                                q(signature),
                            ))
                            .await?,
                            "f"
                        );
                    }
                    save_briefing_default(&db, &draft_job, &payload).await?;
                    db.sql(&format!(
                        "delete from public.job_sessions where job_id={};delete from public.job_requirements where job_id={};delete from public.jobs where id={};",
                        q(&draft_job),
                        q(&draft_job),
                        q(&draft_job),
                    ))
                    .await?;
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from private.job_briefings where job_id={}",
                            q(&draft_job),
                        ))
                        .await?,
                        "0"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from private.job_briefing_requests where job_id={}",
                            q(&draft_job),
                        ))
                        .await?,
                        "0"
                    );
                    Ok(())
                },
            )
            .await?;
        }

        println!(
            "\n{checks} job briefing PostgreSQL checks passed (optional references, contact release/revocation, concurrency, retry identity and immutable commercial history)."
        );
        Ok(())
    })
    .await
    .expect("db_job_briefing failed");
}
