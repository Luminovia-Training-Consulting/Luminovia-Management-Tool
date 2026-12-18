//! Ported from `scripts/academy-course-creation-db-tests.mjs`.
//! Verify the existing course maker and exact-release write gate in both dedicated editions.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{QaError, random_uuid};

const MAKE_PATH: &str = "/rpc/save_course_run";
const CHOICES_PATH: &str = "/rpc/academy_course_draft_options";
const DRAFT_PATH: &str = "/rpc/academy_create_course_draft";
const RECOVER_PATH: &str = "/rpc/course_creator_drafts";
const CREATOR_PATH: &str = "/rpc/course_creator_draft_action";

fn gate(path: &str, method: &str) -> String {
    format!(
        "set local request.path={}; set local request.method={};\n    select public.require_portal_access();",
        q(path),
        q(method),
    )
}

async fn wait_for_transaction(db: &TestDatabase, tag: &str) -> Result<(), QaError> {
    for _ in 0..100 {
        let ready = db
            .sql(&format!(
                "select exists(select 1 from pg_stat_activity\n      where datname=current_database() and application_name={}\n        and wait_event='PgSleep')",
                q(tag),
            ))
            .await?;
        if ready == "t" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    Err(QaError::new(
        "Fictional academy configuration transaction did not hold its barrier",
    ))
}

fn validate_response(path: &str, data: &Value) -> Result<(), QaError> {
    ContractValidator::academy().validate_path_response(
        &format!("/rest/v1{path}"),
        "post",
        200,
        data,
    )
}

fn parse_ms(raw: &str) -> i64 {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .unwrap_or_else(|e| panic!("invalid RFC3339 timestamp '{raw}': {e}"));
    (dt.unix_timestamp_nanos() / 1_000_000) as i64
}

fn merge_json(base: &Value, changes: &Value) -> Value {
    let mut map = base.as_object().expect("base object").clone();
    if let Some(patch) = changes.as_object() {
        for (k, v) in patch {
            map.insert(k.clone(), v.clone());
        }
    }
    Value::Object(map)
}

async fn run_academy_course_creation(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_course_creation", move |db: Arc<TestDatabase>| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let learner = random_uuid();
        let org = random_uuid();
        let template = random_uuid();
        let archived_org = random_uuid();
        let archived_template = random_uuid();

        let key = AcademyKeyPair::generate()?;
        let now = now_ms();
        let date = |days: i64| -> Result<String, QaError> {
            format_utc_millis(now + days * 86_400_000)
        };
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: "ab".repeat(20),
            issued_at: date(-8)?,
            starts_at: date(-5)?,
            expires_at: date(20)?,
            grace_until: date(25)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 20,
                storage_bytes: 2_000_000,
                api_requests_per_minute: 60,
            },
        };
        let envelope = sign_academy_licence(&terms, &key.signing_key)?;
        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope,
                public_key: key.verifying_key,
                expected: AcademyExpected::from(&terms),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      ({},'manager@example.invalid',now()),
      ({},'teacher@example.invalid',now()),
      ({},'learner@example.invalid',now());
    insert into public.user_roles(user_id,role) values
      ({},'management'),({},'lecturer'),({},'participant');
    delete from public.role_permissions where role='management' and permission='jobs.manage';
    insert into public.organisations(id,name,archived_at) values
      ({},'Fictional Academy',null),({},'Archived Academy',now());
    insert into public.course_templates(id,title,archived_at) values
      ({},'Fictional Workshop',null),({},'Archived Workshop',now());",
            q(&manager),
            q(&teacher),
            q(&learner),
            q(&manager),
            q(&teacher),
            q(&learner),
            q(&org),
            q(&archived_org),
            q(&template),
            q(&archived_template),
        ))
        .await?;

        let sessions = json!([
            {
                "starts_at": "2028-07-13T08:00:00+10:00",
                "ends_at": "2028-07-13T09:00:00+10:00",
            },
            {
                "starts_at": "2028-07-13T09:00:00+10:00",
                "ends_at": "2028-07-13T10:00:00+10:00",
            },
        ]);
        let payload = json!({
            "organisation_id": org,
            "template_id": template,
            "time_zone": "Australia/Brisbane",
            "delivery_type": "online",
            "venue": "",
            "sessions": sessions,
        });

        let save_sql = |changes: &Value, id: Option<&str>| -> String {
            let merged = merge_json(&payload, changes);
            let id_sql = match id {
                Some(v) => q(v),
                None => "null".to_owned(),
            };
            format!(
                "select public.save_course_run({id_sql}, {}::jsonb)",
                q(&merged.to_string()),
            )
        };
        let save = |who: &str, changes: Value, id: Option<&str>| {
            let stmt = format!("{} {}", gate(MAKE_PATH, "POST"), save_sql(&changes, id));
            let who = who.to_owned();
            let db = db.clone();
            async move { db.actor(&who, &stmt).await }
        };
        let configure = |enabled: bool, release: &str| -> String {
            format!(
                "select private.configure_academy_course_access({},{},{enabled})",
                q(&installation),
                q(release),
            )
        };
        let terms_json = serde_json::to_value(&terms)?;
        let renew = |changes: Value| {
            let merged = merge_json(&terms_json, &changes);
            let stmt = format!(
                "select private.apply_verified_installation_licence({}::jsonb)",
                q(&merged.to_string()),
            );
            let db = db.clone();
            async move { db.sql(&stmt).await }
        };
        let choices = |who: &str, org_search: &str, template_search: &str| {
            let stmt = format!(
                "{} select coalesce(public.academy_course_draft_options({},{})::text,'null')",
                gate(CHOICES_PATH, "POST"),
                q(org_search),
                q(template_search),
            );
            let who = who.to_owned();
            let db = db.clone();
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let draft_payload = json!({
            "time_zone": payload["time_zone"],
            "delivery_type": payload["delivery_type"],
            "venue": payload["venue"],
            "sessions": sessions,
        });
        let draft_request = random_uuid();
        let draft = |who: &str,
                     id: &str,
                     company: &str,
                     chosen: Option<&str>,
                     title: Option<&str>,
                     body: Value| {
            let chosen_sql = match chosen {
                Some(c) => q(c),
                None => "null".to_owned(),
            };
            let title_sql = match title {
                Some(t) => q(t),
                None => "null".to_owned(),
            };
            let stmt = format!(
                "{} select public.academy_create_course_draft({},{},{chosen_sql},{title_sql},{}::jsonb)",
                gate(DRAFT_PATH, "POST"),
                q(id),
                q(company),
                q(&body.to_string()),
            );
            let who = who.to_owned();
            let db = db.clone();
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let draft_default = |who: &str| {
            draft(
                who,
                &draft_request,
                &org,
                None,
                Some("Fictional reusable workshop"),
                draft_payload.clone(),
            )
        };

        let creator_id = random_uuid();
        let recover = |who: &str, id: Option<&str>| {
            let id_sql = match id {
                Some(v) => q(v),
                None => "null".to_owned(),
            };
            let stmt = format!(
                "{} select public.course_creator_drafts({id_sql})",
                gate(RECOVER_PATH, "POST"),
            );
            let who = who.to_owned();
            let db = db.clone();
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let creator_action = |who: &str, action: &str, revision: i64, body: Value| {
            let stmt = format!(
                "{} select public.course_creator_draft_action({},{},{revision},{}::jsonb)",
                gate(CREATOR_PATH, "POST"),
                q(action),
                q(&creator_id),
                q(&body.to_string()),
            );
            let who = who.to_owned();
            let db = db.clone();
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        for err_fut in [
            save(&manager, json!({}), None).await.err(),
            choices(&manager, "", "").await.err(),
            draft_default(&manager).await.err(),
            recover(&manager, Some(&creator_id)).await.err(),
            db.actor(&manager, &save_sql(&json!({}), None)).await.err(),
        ] {
            let err = err_fut.expect("expected 42501 before access enabled");
            assert!(err.matches("42501"), "{err}");
        }

        db.sql(&configure(true, &terms.release_commit)).await?;

        for err in [
            save(&teacher, json!({}), None).await.expect_err("teacher denied"),
            save(&learner, json!({}), None).await.expect_err("learner denied"),
            db.actor(&manager, &gate(MAKE_PATH, "GET"))
                .await
                .expect_err("GET denied"),
            db.actor(&manager, &gate(MAKE_PATH, "HEAD"))
                .await
                .expect_err("HEAD denied"),
            db.actor(&manager, &gate("/course_runs", "POST"))
                .await
                .expect_err("/course_runs denied"),
            db.actor(&manager, &gate("/rpc/save_course_template", "POST"))
                .await
                .expect_err("save_course_template denied"),
            db.actor(&manager, &gate("/rpc/create_course_run_job", "POST"))
                .await
                .expect_err("create_course_run_job denied"),
        ] {
            assert!(err.matches("42501"), "{err}");
        }

        for role in ["anon", "service_role"] {
            let err = db
                .sql(&format!("set role {role}; {}", save_sql(&json!({}), None)))
                .await
                .expect_err("role denied");
            assert!(err.matches("42501"), "{role}: {err}");
        }

        // Input rejection rolls back the run, all previous session inserts and the audit entry.
        let mut invalid_cases = vec![
            {
                let mut m = payload.as_object().expect("obj").clone();
                m.remove("sessions");
                Value::Object(m)
            },
            json!({ "sessions": [] }),
            json!({ "sessions": [sessions[0], sessions[0]] }),
            json!({ "sessions": [sessions[0], { "starts_at": sessions[1]["starts_at"] }] }),
            json!({
                "sessions": [
                    { "starts_at": "2028-07-13T08:00:00", "ends_at": sessions[0]["ends_at"] },
                ]
            }),
            json!({ "organisation_id": archived_org }),
            json!({ "organisation_id": Value::Null }),
            json!({ "template_id": archived_template }),
            json!({ "time_zone": "Not/AZone" }),
            json!({ "published": true }),
            json!({ "archived": true }),
            json!({ "contact_id": random_uuid() }),
        ];
        // Note: first case already removed "sessions", so pass payload minus sessions via save_sql
        // directly; for the remaining cases, merge_json overwrites fields on payload.
        let no_sessions_payload = invalid_cases.remove(0);
        let no_sessions_stmt = format!(
            "{} select public.save_course_run(null, {}::jsonb)",
            gate(MAKE_PATH, "POST"),
            q(&no_sessions_payload.to_string()),
        );
        let err = db
            .actor(&manager, &no_sessions_stmt)
            .await
            .expect_err("expected 22023 when sessions omitted");
        assert!(err.matches("22023"), "{err}");
        assert_eq!(db.sql("select count(*) from public.course_runs").await?, "0");
        assert_eq!(
            db.sql("select count(*) from public.course_sessions").await?,
            "0"
        );

        for invalid in invalid_cases {
            let err = save(&manager, invalid, None)
                .await
                .expect_err("expected 22023 for invalid save_course_run input");
            assert!(err.matches("22023"), "{err}");
            assert_eq!(db.sql("select count(*) from public.course_runs").await?, "0");
            assert_eq!(
                db.sql("select count(*) from public.course_sessions").await?,
                "0"
            );
        }

        let run = save(&manager, json!({}), None).await?;
        assert_eq!(run.len(), 36);
        assert!(
            run.bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-')),
            "invalid uuid run: {run}"
        );

        let workspace = |who: &str| {
            let stmt = format!(
                "{} select public.course_workspace({})",
                gate("/rpc/course_workspace", "GET"),
                q(&run),
            );
            let who = who.to_owned();
            let db = db.clone();
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let saved = workspace(&manager).await?;
        assert_eq!(saved["id"], run);
        assert_eq!(saved["time_zone"], payload["time_zone"]);
        assert_eq!(saved["title"], "Fictional Workshop");
        let saved_times: Vec<(i64, i64)> = saved["sessions"]
            .as_array()
            .expect("saved sessions")
            .iter()
            .map(|s| {
                (
                    parse_ms(s["starts_at"].as_str().expect("starts_at")),
                    parse_ms(s["ends_at"].as_str().expect("ends_at")),
                )
            })
            .collect();
        let expected_times: Vec<(i64, i64)> = sessions
            .as_array()
            .expect("sessions")
            .iter()
            .map(|s| {
                (
                    parse_ms(s["starts_at"].as_str().expect("starts_at")),
                    parse_ms(s["ends_at"].as_str().expect("ends_at")),
                )
            })
            .collect();
        assert_eq!(saved_times, expected_times);

        let err = workspace(&teacher)
            .await
            .expect_err("expected 42501 for teacher workspace");
        assert!(err.matches("42501"), "{err}");
        let err = save(&manager, json!({}), Some(&run))
            .await
            .expect_err("expected 42501 when updating existing run");
        assert!(err.matches("42501"), "{err}");
        let err = db
            .actor(&manager, &save_sql(&json!({}), Some(&run)))
            .await
            .expect_err("expected 42501 without gate");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            db.sql(&format!(
                "select published from public.course_runs where id={}",
                q(&run),
            ))
            .await?,
            "f"
        );
        assert_eq!(db.sql("select count(*) from public.jobs").await?, "0");
        assert_eq!(
            db.sql("select count(*) from private.academy_course_instructors")
                .await?,
            "0"
        );
        assert_eq!(
            db.sql("select count(*) from public.assignment_sessions")
                .await?,
            "0"
        );
        assert_eq!(
            db.sql("select count(*) from private.claim_revenue_ledger")
                .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events\n      where action='course.run.saved' and resource_id={} and actor_id={}\n        and details='{{\"created\":true,\"session_count\":2}}'::jsonb",
                q(&run),
                q(&manager),
            ))
            .await?,
            "1"
        );

        // A request can pass the REST precheck just before an operator closes the
        // profile. Hold that uncommitted closure until the writer waits on the
        // same lock, then verify the writer rechecks the configuration on wake.
        let holder = format!("academy-close-{}", &random_uuid()[..8]);
        let writer = format!("academy-write-{}", &random_uuid()[..8]);
        let close_sql = format!(
            "begin; set local application_name={};\n      {};\n      do $barrier$ declare deadline timestamptz := clock_timestamp()+interval '10 seconds'; begin loop\n        perform pg_stat_clear_snapshot();\n        exit when exists(select 1 from pg_stat_activity where datname=current_database()\n          and application_name={} and wait_event_type='Lock');\n        if clock_timestamp()>deadline then raise exception 'Academy writer did not wait for profile lock'; end if;\n        perform pg_sleep(0.03);\n      end loop; end;$barrier$; commit;",
            q(&holder),
            configure(false, &terms.release_commit),
            q(&writer),
        );
        let db_close = db.clone();
        let close_handle = tokio::spawn(async move { db_close.sql(&close_sql).await });
        wait_for_transaction(&db, &holder).await?;
        let writer_stmt = format!(
            "set local application_name={}; {} {}",
            q(&writer),
            gate(MAKE_PATH, "POST"),
            save_sql(&json!({}), None),
        );
        let err = db
            .actor(&manager, &writer_stmt)
            .await
            .expect_err("expected 42501 when profile closed concurrently");
        assert!(err.matches("42501"), "{err}");
        close_handle
            .await
            .map_err(|e| QaError::new(format!("close task panicked: {e}")))??;

        let err = save(&manager, json!({}), None)
            .await
            .expect_err("expected 42501 after close");
        assert!(err.matches("42501"), "{err}");
        db.sql(&configure(true, &terms.release_commit)).await?;

        let next_release = "cd".repeat(20);
        renew(json!({ "release_commit": next_release, "issued_at": date(-7)? })).await?;
        for err in [
            save(&manager, json!({}), None)
                .await
                .expect_err("expected 42501 on release mismatch"),
            db.actor(&manager, &save_sql(&json!({}), None))
                .await
                .expect_err("expected 42501 on release mismatch without gate"),
            choices(&manager, "", "")
                .await
                .expect_err("expected 42501 on choices"),
            draft_default(&manager)
                .await
                .expect_err("expected 42501 on draft"),
        ] {
            assert!(err.matches("42501"), "{err}");
        }

        db.sql(&configure(true, &next_release)).await?;
        assert_eq!(workspace(&manager).await?["id"], run);

        renew(json!({
            "release_commit": next_release,
            "issued_at": date(-6)?,
            "expires_at": date(-2)?,
        }))
        .await?;
        assert_eq!(workspace(&manager).await?["id"], run);
        for err in [
            recover(&manager, Some(&creator_id))
                .await
                .expect_err("expected 42501 during grace"),
            creator_action(&manager, "discard", 1, json!({}))
                .await
                .expect_err("expected 42501 during grace"),
            save(&manager, json!({}), None)
                .await
                .expect_err("expected 42501 during grace"),
            db.actor(&manager, &save_sql(&json!({}), None))
                .await
                .expect_err("expected 42501 during grace without gate"),
        ] {
            assert!(err.matches("42501"), "{err}");
        }

        renew(json!({
            "release_commit": next_release,
            "issued_at": date(-5)?,
            "expires_at": date(-2)?,
            "grace_until": date(-1)?,
        }))
        .await?;
        for err in [
            save(&manager, json!({}), None)
                .await
                .expect_err("expected 42501 when expired"),
            workspace(&manager)
                .await
                .expect_err("expected 42501 on workspace when expired"),
            recover(&manager, Some(&creator_id))
                .await
                .expect_err("expected 42501 on recover when expired"),
        ] {
            assert!(err.matches("42501"), "{err}");
        }
        assert_eq!(db.sql("select count(*) from public.course_runs").await?, "1");
        assert_eq!(
            db.sql("select count(*) from public.course_sessions").await?,
            "2"
        );

        renew(json!({
            "release_commit": next_release,
            "issued_at": date(-4)?,
            "starts_at": date(-3)?,
        }))
        .await?;

        let catalogue = choices(&manager, "academy", "workshop").await?;
        assert_eq!(
            catalogue,
            json!({
                "organisations": [{ "id": org, "name": "Fictional Academy" }],
                "templates": [{ "id": template, "title": "Fictional Workshop" }],
            })
        );
        validate_response(CHOICES_PATH, &catalogue)?;
        assert_eq!(
            choices(&manager, "%", "%").await?,
            json!({
                "organisations": [],
                "templates": [],
            })
        );
        for user in [&learner, &teacher] {
            assert_eq!(choices(user, "", "").await?, Value::Null);
            let err = draft_default(user)
                .await
                .expect_err("expected 42501 for non-manager draft");
            assert!(err.matches("42501"), "{err}");
        }
        let err = db
            .actor(&manager, &gate(CHOICES_PATH, "GET"))
            .await
            .expect_err("expected 42501 for GET choices");
        assert!(err.matches("42501"), "{err}");

        for err in [
            draft(
                &manager,
                &draft_request,
                &archived_org,
                None,
                Some("Fictional reusable workshop"),
                draft_payload.clone(),
            )
            .await
            .expect_err("expected 22023 for archived org"),
            draft(
                &manager,
                &draft_request,
                &org,
                Some(&template),
                Some("Fictional reusable workshop"),
                draft_payload.clone(),
            )
            .await
            .expect_err("expected 22023 for template + title"),
            draft(
                &manager,
                &draft_request,
                &org,
                Some(&archived_template),
                None,
                draft_payload.clone(),
            )
            .await
            .expect_err("expected 22023 for archived template"),
            draft(
                &manager,
                &draft_request,
                &org,
                None,
                Some("Fictional reusable workshop"),
                merge_json(
                    &draft_payload,
                    &json!({ "sessions": [sessions[0], sessions[0]] }),
                ),
            )
            .await
            .expect_err("expected 22023 for duplicate sessions"),
        ] {
            assert!(err.matches("22023"), "{err}");
        }
        assert_eq!(
            db.sql(
                "select count(*) from public.course_templates where title='Fictional reusable workshop'",
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.sql("select count(*) from private.academy_course_draft_requests")
                .await?,
            "0"
        );

        let (first_res, repeat_res) = tokio::join!(draft_default(&manager), draft_default(&manager));
        let first = first_res?;
        let repeat = repeat_res?;
        assert_eq!(repeat, first);
        validate_response(DRAFT_PATH, &first)?;
        assert_eq!(
            db.sql(
                "select count(*) from public.course_templates where title='Fictional reusable workshop'",
            )
            .await?,
            "1"
        );
        let first_run_id = first["course_run_id"]
            .as_str()
            .expect("first.course_run_id");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_sessions where course_run_id={}",
                q(first_run_id),
            ))
            .await?,
            "2"
        );
        let err = draft(
            &manager,
            &draft_request,
            &org,
            None,
            Some("Changed request title"),
            draft_payload.clone(),
        )
        .await
        .expect_err("expected PT409 for changed title on same request id");
        assert!(err.matches("PT409"), "{err}");

        let from_existing_id = random_uuid();
        let first_template_id = first["template_id"].as_str().expect("first.template_id");
        let from_existing = draft(
            &manager,
            &from_existing_id,
            &org,
            Some(first_template_id),
            None,
            draft_payload.clone(),
        )
        .await?;
        assert_ne!(from_existing["course_run_id"], first["course_run_id"]);
        assert_eq!(from_existing["template_id"], first["template_id"]);

        let schedule_path = "/rpc/academy_draft_schedule";
        let revise_path = "/rpc/academy_save_draft_schedule";
        let schedule = |who: &str, course: &str| {
            let stmt = format!(
                "{} select coalesce(public.academy_draft_schedule({})::text,'null')",
                gate(schedule_path, "POST"),
                q(course),
            );
            let who = who.to_owned();
            let db = db.clone();
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let revise = |who: &str, revision: i64, changes: Value| {
            let stmt = format!(
                "{} select public.academy_save_draft_schedule({},{revision},{}::jsonb)",
                gate(revise_path, "POST"),
                q(first_run_id),
                q(&changes.to_string()),
            );
            let who = who.to_owned();
            let db = db.clone();
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let original = schedule(&manager, first_run_id).await?;
        validate_response(schedule_path, &original)?;
        assert_eq!(original["revision"], 1);

        let from_existing_run_id = from_existing["course_run_id"]
            .as_str()
            .expect("from_existing.course_run_id");
        let foreign_session = schedule(&manager, from_existing_run_id).await?["sessions"][0].clone();
        let change = json!({
            "time_zone": "Australia/Brisbane",
            "venue": "Fictional workshop room",
            "delivery_type": "onsite",
            "sessions": [
                {
                    "id": original["sessions"][0]["id"],
                    "starts_at": "2028-07-14T08:00:00+10:00",
                    "ends_at": "2028-07-14T09:00:00+10:00",
                },
                {
                    "id": Value::Null,
                    "starts_at": "2028-07-14T10:00:00+10:00",
                    "ends_at": "2028-07-14T11:00:00+10:00",
                },
            ],
        });

        let err = schedule(&learner, first_run_id)
            .await
            .expect_err("expected 42501 for learner schedule");
        assert!(err.matches("42501"), "{err}");
        let err = revise(&teacher, 1, change.clone())
            .await
            .expect_err("expected 42501 for teacher revise");
        assert!(err.matches("42501"), "{err}");
        let err = revise(
            &manager,
            1,
            merge_json(&change, &json!({ "sessions": [foreign_session] })),
        )
        .await
        .expect_err("expected 22023 for foreign session");
        assert!(err.matches("22023"), "{err}");
        let err = revise(
            &manager,
            1,
            merge_json(
                &change,
                &json!({ "sessions": [change["sessions"][0], change["sessions"][0]] }),
            ),
        )
        .await
        .expect_err("expected 22023 for duplicate schedule sessions");
        assert!(err.matches("22023"), "{err}");
        assert_eq!(schedule(&manager, first_run_id).await?, original);

        let (updated_res, retry_res) = tokio::join!(
            revise(&manager, 1, change.clone()),
            revise(&manager, 1, change.clone()),
        );
        let updated = updated_res?;
        let retry = retry_res?;
        assert_eq!(retry, updated);
        assert_eq!(updated["revision"], 2);
        assert_eq!(updated["sessions"][0]["id"], original["sessions"][0]["id"]);
        assert_ne!(updated["sessions"][1]["id"], original["sessions"][1]["id"]);
        assert_eq!(
            parse_ms(updated["sessions"][1]["starts_at"].as_str().expect("starts_at")),
            parse_ms(change["sessions"][1]["starts_at"].as_str().expect("starts_at")),
        );
        validate_response(revise_path, &updated)?;

        let err = revise(
            &manager,
            1,
            merge_json(&change, &json!({ "venue": "Conflicting room" })),
        )
        .await
        .expect_err("expected PT409 on stale revision");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action='academy.course.schedule_updated' and resource_id={}",
                q(first_run_id),
            ))
            .await?,
            "1"
        );

        let history_path = "/rpc/course_timeline";
        let history = |who: &str| {
            let stmt = format!(
                "{} select public.course_timeline({})",
                gate(history_path, "GET"),
                q(first_run_id),
            );
            let who = who.to_owned();
            let db = db.clone();
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let milestones = history(&manager).await?;
        validate_response(history_path, &milestones)?;
        assert_eq!(
            milestones
                .as_array()
                .expect("milestones array")
                .iter()
                .filter(|m| m["kind"] == "schedule")
                .count(),
            1
        );
        let err = history(&learner)
            .await
            .expect_err("expected 42501 for learner timeline");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "update public.course_runs set published=true where id={}",
            q(first_run_id),
        ))
        .await?;
        assert_eq!(schedule(&manager, first_run_id).await?, Value::Null);
        let err = revise(&manager, 2, change.clone())
            .await
            .expect_err("expected PT409 after publish");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(
            db.sql(&format!(
                "select venue from public.course_runs where id={}",
                q(first_run_id),
            ))
            .await?,
            change["venue"].as_str().expect("venue")
        );

        db.sql(&format!(
            "update public.course_runs set archived_at=now() where id={}",
            q(first_run_id),
        ))
        .await?;
        let err = draft_default(&manager)
            .await
            .expect_err("expected PT409 after archive");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(db.sql("select count(*) from public.jobs").await?, "0");

        let snapshot = json!({
            "run": merge_json(
                &payload,
                &json!({
                    "template_id": "",
                    "archived": false,
                    "sessions": [{ "starts_at": "2028-07-13T08:00", "ends_at": "" }],
                }),
            ),
            "content": {
                "title": "Recovered workshop",
                "description": "Academy-only draft description",
                "syllabus": "",
                "prerequisites": "",
                "topic_ids": [],
                "archived": false,
            },
        });
        let err = recover(&learner, Some(&creator_id))
            .await
            .expect_err("expected 42501 for learner recover");
        assert!(err.matches("42501"), "{err}");
        let err = creator_action(&teacher, "save", 0, snapshot.clone())
            .await
            .expect_err("expected 42501 for teacher save");
        assert!(err.matches("42501"), "{err}");

        let progress = creator_action(&manager, "save", 0, snapshot.clone()).await?;
        validate_response(CREATOR_PATH, &progress)?;
        validate_response(CREATOR_PATH, &progress)?;
        assert_eq!(progress["course_run_id"], Value::Null);
        assert_eq!(recover(&manager, Some(&creator_id)).await?[0]["payload"], snapshot);
        assert_eq!(recover(&manager, None).await?[0]["payload"], Value::Null);

        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'management')",
            q(&teacher),
        ))
        .await?;
        assert_eq!(recover(&teacher, Some(&creator_id)).await?, json!([]));
        let err = creator_action(&teacher, "discard", 1, json!({}))
            .await
            .expect_err("expected 42501 for other manager discard");
        assert!(err.matches("42501"), "{err}");

        let mut content = snapshot["content"].as_object().expect("content").clone();
        content.remove("archived");
        let confirmation = json!({
            "run": merge_json(&payload, &json!({ "template_id": "" })),
            "content": Value::Object(content),
            "next_action": "course",
        });

        let err = creator_action(
            &manager,
            "create_course",
            1,
            merge_json(&confirmation, &json!({ "next_action": "offer" })),
        )
        .await
        .expect_err("expected 42501 for next_action=offer");
        assert!(err.matches("42501"), "{err}");

        let err = creator_action(
            &manager,
            "create_course",
            1,
            merge_json(
                &confirmation,
                &json!({ "run": merge_json(&confirmation["run"], &json!({ "organisation_id": archived_org })) }),
            ),
        )
        .await
        .expect_err("expected 22023 for archived org");
        assert!(err.matches("22023"), "{err}");

        let created = creator_action(&manager, "create_course", 1, confirmation.clone()).await?;
        validate_response(CREATOR_PATH, &created)?;
        assert_eq!(created["state"], "created");
        assert_eq!(
            creator_action(&manager, "create_course", 1, confirmation).await?,
            created
        );
        let created_run_id = created["course_run_id"]
            .as_str()
            .expect("created.course_run_id");
        assert_eq!(
            db.sql(&format!(
                "select published from public.course_runs where id={}",
                q(created_run_id),
            ))
            .await?,
            "f"
        );
        assert_eq!(db.sql("select count(*) from public.jobs").await?, "0");

        let recovered = recover(&manager, Some(&creator_id)).await?;
        validate_response(RECOVER_PATH, &recovered)?;
        validate_response(CREATOR_PATH, &created)?;
        let confirmed = recovered[0].clone();
        validate_response(RECOVER_PATH, &json!([confirmed]))?;
        assert_eq!(confirmed["course_run_id"], created["course_run_id"]);

        println!(
            "PASS {edition} course creation and draft edits, stable session IDs, template reuse, exact retries, publication lock, grace and expiry"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_creation_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_course_creation_self_hosted") {
        return;
    }
    run_academy_course_creation("customer-self-hosted")
        .await
        .expect("db_academy_course_creation_self_hosted failed");
}

#[tokio::test]
async fn db_academy_course_creation_managed() {
    if !qa::require_portal_test_mode("db_academy_course_creation_managed") {
        return;
    }
    run_academy_course_creation("customer-managed")
        .await
        .expect("db_academy_course_creation_managed failed");
}
