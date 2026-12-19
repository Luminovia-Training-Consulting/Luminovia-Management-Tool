#![cfg(feature = "finance-db")]

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rsa::{
    PrivateKey,
    rand_core::{TryCryptoRng, TryRng},
    traits::PublicKeyParts,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::Arc;

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::{ContractValidator, assert_zod_schema};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

struct OsTryRng;

impl TryRng for OsTryRng {
    type Error = getrandom::Error;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut buf = [0_u8; 4];
        getrandom::fill(&mut buf)?;
        Ok(u32::from_le_bytes(buf))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut buf = [0_u8; 8];
        getrandom::fill(&mut buf)?;
        Ok(u64::from_le_bytes(buf))
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        getrandom::fill(dest)
    }
}

impl TryCryptoRng for OsTryRng {}

fn generate_rsa_jwk(kid: &str) -> Result<Value, QaError> {
    let mut rng = OsTryRng;
    let priv_key = PrivateKey::new(&mut rng, 2048)
        .map_err(|err| QaError::new(format!("RSA key generation failed: {err}")))?;
    let pub_key = priv_key.to_public_key();
    let n = URL_SAFE_NO_PAD.encode(pub_key.n_bytes());
    let e = URL_SAFE_NO_PAD.encode(pub_key.e_bytes());
    Ok(json!({
        "kty": "RSA",
        "n": n,
        "e": e,
        "kid": kid,
    }))
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching {pattern:?}, got: {err}"
    );
}

fn assert_rejects_any<T: std::fmt::Debug>(res: Result<T, QaError>, patterns: &[&str]) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        patterns.iter().any(|p| err.matches(p)),
        "expected error matching one of {patterns:?}, got: {err}"
    );
}

fn assert_hex64(val: &Value) {
    let s = val.as_str().expect("expected hex string");
    assert!(
        s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "expected 64-char lowercase hex, got {s:?}"
    );
}

fn parse_ts_ms(s: &str) -> Result<i64, QaError> {
    let ts = jiff::Timestamp::from_str(s)
        .map_err(|err| QaError::new(format!("Invalid timestamp {s:?}: {err}")))?;
    Ok(ts.as_millisecond())
}

fn json_as_f64(val: &Value) -> Option<f64> {
    val.as_f64()
        .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()))
}

fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse::<f64>().expect("rounded finite")
}

fn sorted_keys(obj: &Value) -> Vec<String> {
    let mut keys: Vec<String> = obj
        .as_object()
        .expect("expected JSON object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

fn assert_xapi_archive(val: &Value) -> Result<(), QaError> {
    assert_zod_schema("courseXapiArchiveSchema", val)?;
    let statements = val["statements"]
        .as_array()
        .ok_or_else(|| QaError::new("courseXapiArchiveSchema statements must be an array"))?;
    let mut ids = BTreeSet::new();
    for entry in statements {
        let id = entry["id"]
            .as_str()
            .ok_or_else(|| QaError::new("xAPI statement missing string id"))?;
        if !ids.insert(id.to_owned()) {
            return Err(QaError::new(format!("Statement IDs must be unique: {id}")));
        }
    }
    Ok(())
}

struct Fixture {
    db: Arc<TestDatabase>,
    admin: String,
    teacher: String,
    learner: String,
    second: String,
    third: String,
    client: String,
    foreign: String,
    org: String,
    otherorg: String,
    template: String,
    run: String,
    current: String,
    session: String,
    current_session: String,
    job: String,
    claim: String,
    contact: String,
    wrongcontact: String,
}

impl Fixture {
    async fn sql(&self, text: &str) -> Result<String, QaError> {
        self.db.sql(text).await
    }

    async fn sql_json(&self, text: &str) -> Result<Value, QaError> {
        self.db.sql_json(text).await
    }

    async fn actor(&self, who: &str, text: &str) -> Result<String, QaError> {
        self.db.actor(who, text).await
    }

    async fn actor_json(&self, who: &str, text: &str) -> Result<Value, QaError> {
        self.db.actor_json(who, text).await
    }

    async fn rpc(&self, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
        self.actor_json(
            who,
            &format!("select to_jsonb(public.{name}({}))", args.join(",")),
        )
        .await
    }

    async fn workspace(&self, who: &str, course: &str) -> Result<Value, QaError> {
        self.rpc(who, "course_workspace", &[q(course)]).await
    }

    async fn browser_workspace(&self, who: &str, course: &str) -> Result<Value, QaError> {
        self.actor_json(
            who,
            &format!(
                "\n        set local request.path='/rpc/course_workspace';\n        set local request.method='POST';\n        select public.require_portal_access();\n        select public.course_workspace({},'browser');",
                q(course)
            ),
        )
        .await
    }

    async fn navigation(&self, who: &str, course: &str) -> Result<Value, QaError> {
        self.rpc(who, "course_workspace_navigation", &[q(course)])
            .await
    }

    async fn navigation_picker(
        &self,
        who: &str,
        course: &str,
        include_syllabus: bool,
    ) -> Result<Value, QaError> {
        self.rpc(
            who,
            "course_workspace_navigation",
            &[q(course), include_syllabus.to_string()],
        )
        .await
    }

    async fn action(
        &self,
        who: &str,
        name: &str,
        payload: Value,
        version: i64,
        course: &str,
    ) -> Result<Value, QaError> {
        let payload_str = serde_json::to_string(&payload)?;
        self.rpc(
            who,
            "course_workspace_action",
            &[q(course), q(name), q(&payload_str), version.to_string()],
        )
        .await
    }

    async fn gradebook(
        &self,
        who: &str,
        course: &str,
        offset: i64,
        limit: i64,
    ) -> Result<Value, QaError> {
        self.rpc(
            who,
            "course_gradebook",
            &[q(course), offset.to_string(), limit.to_string()],
        )
        .await
    }
}

#[tokio::test]
async fn db_course_workspace() {
    if !crate::qa::require_portal_test_mode("db_course_workspace") {
        return;
    }

    with_default_test_database("course_workspace", |db| async move {
        let admin = random_uuid();
        let teacher = random_uuid();
        let learner = random_uuid();
        let second = random_uuid();
        let third = random_uuid();
        let client = random_uuid();
        let foreign = random_uuid();

        let users_values = [&admin, &teacher, &learner, &second, &third, &client, &foreign]
            .iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{})", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let confirmed_ids = [&learner, &second, &third]
            .iter()
            .map(|id| q(id))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_values};\n  update auth.users\n  set email_confirmed_at=now()\n  where id in ({confirmed_ids});\n  insert into public.user_roles(user_id, role)\n  values ({}, 'admin'),\n         ({}, 'lecturer'),\n         ({}, 'participant'),\n         ({}, 'participant'),\n         ({}, 'participant'),\n         ({}, 'client'),\n         ({}, 'lecturer');",
            q(&admin),
            q(&teacher),
            q(&learner),
            q(&second),
            q(&third),
            q(&client),
            q(&foreign),
        ))
        .await?;

        let org = random_uuid();
        let otherorg = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let current = random_uuid();
        let session = random_uuid();
        let current_session = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let contact = random_uuid();
        let wrongcontact = random_uuid();
        let membership_a = random_uuid();
        let membership_b = random_uuid();
        let membership_current = random_uuid();

        let run_enrolments = [&learner, &second, &third]
            .iter()
            .map(|id| format!("({},{},'completed',{})", q(&run), q(id), q(&admin)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into public.organisations(id, name)\n               values ({}, 'Fictional course customer'),\n                      ({}, 'Other private customer');\n    insert into public.organisation_contacts(id, organisation_id, name, email, phone, notes)\n    values ({}, {}, 'Fictional course contact', 'course@example.invalid', '+49 40 123', 'Never expose internal notes'),\n           ({}, {}, 'Foreign private contact', 'foreign@example.invalid', '', '');\n    insert into public.client_organisation_memberships(user_id, organisation_id)\n    values ({}, {});\n    insert into public.course_templates(id, title, syllabus)\n    values ({}, 'Fictional practical Linux', 'Practise safe commands');\n    insert into public.course_runs(id, template_id, organisation_id)\n    values ({}, {}, {}),\n           ({}, {}, {});\n    update public.course_runs\n    set venue='https://example.invalid/fictional-course'\n    where id = {};\n    insert into public.course_sessions(id, course_run_id, starts_at, ends_at)\n    values ({}, {}, now() - interval '2 days 1 hour', now() - interval '2 days'),\n           ({}, {}, now() - interval '30 minutes', now() + interval '30 minutes');\n    insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)\n    values ({}, {}, 'Fictional assigned course', 'Fictional customer', 'online', 'filled', 100, 'EUR', 'fixed_total', 100, 'Fictional terms');\n    insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, amount, currency, rate_unit, total_amount, terms, terms_version)\n    values ({}, {}, {}, {}, 100, 'EUR', 'fixed_total', 100, 'Fictional terms', 1);\n    insert into public.course_enrolments(course_run_id, user_id, status, enrolled_by)\n    values {run_enrolments}, ({}, {}, 'enrolled', {});\n    insert into private.company_participant_link_requests(id, organisation_id, requested_by, request_id, luminovia_user_id, target_user_id, status, expires_at)\n    values ('{membership_a}', '{org}', '{admin}', '{}', (select luminovia_user_id from public.profiles where id = '{learner}'), '{learner}', 'accepted', now() + interval '14 days'),\n           ('{membership_b}', '{org}', '{admin}', '{}', (select luminovia_user_id from public.profiles where id = '{second}'), '{second}', 'accepted', now() + interval '14 days'),\n           ('{membership_current}', '{org}', '{admin}', '{}', (select luminovia_user_id from public.profiles where id = '{third}'), '{third}', 'accepted', now() + interval '14 days');\n    insert into private.company_participant_memberships(organisation_id, user_id, status, link_request_id, invited_by, joined_at, version)\n    values ('{org}', '{learner}', 'active', '{membership_a}', '{admin}', now(), 1),\n           ('{org}', '{second}', 'active', '{membership_b}', '{admin}', now(), 1),\n           ('{org}', '{third}', 'active', '{membership_current}', '{admin}', now(), 1);",
            q(&org),
            q(&otherorg),
            q(&contact),
            q(&org),
            q(&wrongcontact),
            q(&otherorg),
            q(&client),
            q(&org),
            q(&template),
            q(&run),
            q(&template),
            q(&org),
            q(&current),
            q(&template),
            q(&org),
            q(&run),
            q(&session),
            q(&run),
            q(&current_session),
            q(&current),
            q(&job),
            q(&run),
            q(&claim),
            q(&job),
            q(&teacher),
            q(&random_uuid()),
            q(&current),
            q(&learner),
            q(&admin),
            random_uuid(),
            random_uuid(),
            random_uuid(),
        ))
        .await?;

        let f = Fixture {
            db,
            admin,
            teacher,
            learner,
            second,
            third,
            client,
            foreign,
            org,
            otherorg,
            template,
            run,
            current,
            session,
            current_session,
            job,
            claim,
            contact,
            wrongcontact,
        };

        f.rpc(
            &f.admin,
            "set_company_premium",
            &[q(&f.org), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
        )
        .await?;

        let mut count = 0_usize;
        macro_rules! check {
            ($name:expr, $fut:expr) => {{
                $fut.await?;
                println!("PASS {}", $name);
                count += 1;
            }};
        }

        check!(
            "Exact course/org/enrolment rights and explicit administrator permission",
            check_rights(&f)
        );
        check!(
            "The internal catalogue uses one current company and keeps independent course roles",
            check_internal_catalogue(&f)
        );
        check!(
            "Course navigation matches current workspace role and feature flags without loading its content",
            check_navigation(&f)
        );
        check!(
            "One-course statistics report completed marks and anonymous ratings only within the company scope",
            check_statistics(&f)
        );
        check!(
            "Company roster and PDFs only include current participants of that company",
            check_company_roster_and_pdfs(&f)
        );
        check!(
            "Concurrent spreadsheet retries commit exactly once and failed writes leave no receipt",
            check_import_table_row(&f)
        );
        check!(
            "An enrolment retry confirms the original write after the eligible candidate disappears",
            check_enrolment_retry(&f)
        );
        check!(
            "Shared checklist is real CAS state; learner cannot write, client sees only selected rows",
            check_preparation_checklist(&f)
        );
        check!(
            "Course contact is explicitly selected from matching organisation without private notes",
            check_course_contact(&f)
        );
        check!(
            "Exact clean material version grants and receipts do not widen normal document RLS",
            check_materials_and_metadata(&f)
        );
        check!(
            "Course files follow exact download and removal authority by audience and current role",
            check_course_files_authority(&f)
        );
        check!(
            "Personal notebook is owner-only while course Q&A admits enrolled learners and assigned teachers",
            check_notebook_and_qa(&f)
        );
        check!(
            "Check-in is only self-reported within the actual session window; staff verification is audited and corrected by CAS",
            check_attendance_checkin(&f)
        );
        check!(
            "The browser skips legacy attendance data without changing course access or the original RPC",
            check_browser_compact_projection(&f)
        );
        check!(
            "Post-course feedback hides author identity and withholds ordinary summaries until three responses",
            check_feedback_anonymity(&f)
        );
        check!(
            "Published mini-quiz withholds answers, caps attempts and makes accepted retries idempotent",
            check_mini_quiz(&f)
        );
        check!(
            "Completion requires verified attendance, completed enrolment and quiz pass, then preserves immutable facts",
            check_completion_and_xapi(&f)
        );
        check!(
            "Gradebook scopes previews and publishes and corrects a learner's grade by policy and revision",
            check_gradebook(&f)
        );
        check!(
            "Client repeat booking creates only a fresh idempotent request with future dates and retained quote",
            check_repeat_client_request(&f)
        );
        check!(
            "Portfolio entries are private and named shares provide exactly one immutable revision",
            check_portfolio_entries(&f)
        );
        check!(
            "Scanned portfolio files require both a matching version and a current named share",
            check_portfolio_evidence(&f)
        );
        check!(
            "Course milestones contain bounded history for current staff and omit audit actors and details",
            check_course_timeline(&f)
        );
        check!(
            "LTI tool registration and launch bind current course roles, Auth sessions and one-time proof",
            check_lti_registration_and_launch(&f)
        );
        check!(
            "Weighted course grades hold current assessment evidence and versioned review and release rules",
            check_weighted_gradebook(&f)
        );
        check!(
            "Membership and account revocation remove course documents with existing identities",
            check_revocation_removal(&f)
        );
        check!(
            "Attendance follow-up matches the entire roster before taking the first page",
            check_attendance_followup_pagination(&f)
        );
        check!(
            "The course catalogue keeps its legacy shape and pages and searches the entire authorised scope",
            check_catalogue_pagination_and_search(&f)
        );

        println!("Passed {count} real course workspace PostgreSQL groups.");
        Ok(())
    })
    .await
    .expect("db_course_workspace failed");
}

async fn check_rights(f: &Fixture) -> Result<(), QaError> {
    let learner_workspace = f.workspace(&f.learner, &f.run).await?;
    assert_eq!(learner_workspace["access"]["learner"], true);
    assert_eq!(
        learner_workspace["venue"],
        "https://example.invalid/fictional-course"
    );
    assert_eq!(
        f.workspace(&f.teacher, &f.run).await?["access"]["teacher"],
        true
    );
    assert_eq!(
        f.workspace(&f.client, &f.run).await?["access"]["client"],
        true
    );
    assert_rejects(f.workspace(&f.foreign, &f.run).await, "42501");
    assert_eq!(
        f.workspace(&f.admin, &f.run).await?["access"]["manager"],
        true
    );
    assert_eq!(
        f.rpc(&f.foreign, "my_course_workspaces", &[])
            .await?
            .as_array()
            .expect("array")
            .len(),
        0
    );
    Ok(())
}

async fn check_internal_catalogue(f: &Fixture) -> Result<(), QaError> {
    let owned_template = random_uuid();
    let foreign_template = random_uuid();
    let foreign_run = random_uuid();
    let foreign_session = random_uuid();
    let course_ids = [f.run.as_str(), foreign_run.as_str()]
        .into_iter()
        .map(q)
        .collect::<Vec<_>>()
        .join(",");
    let session_ids = [f.session.as_str(), foreign_session.as_str()]
        .into_iter()
        .map(q)
        .collect::<Vec<_>>()
        .join(",");
    let template_ids = [
        f.template.as_str(),
        owned_template.as_str(),
        foreign_template.as_str(),
    ]
    .into_iter()
    .map(q)
    .collect::<Vec<_>>()
    .join(",");

    let catalogue = |who: &str| {
        let who = who.to_owned();
        let sql_text = format!(
            "\n          select jsonb_build_object(\n            'runs', array(select id from public.course_runs where id in ({course_ids}) order by id),\n            'sessions', array(select id from public.course_sessions where id in ({session_ids}) order by id),\n            'templates', array(select id from public.course_templates where id in ({template_ids}) order by id)\n          )"
        );
        async move { f.actor_json(&who, &sql_text).await }
    };
    let search_courses = || async {
        let result = f
            .rpc(
                &f.client,
                "unified_search",
                &[q("Fictional practical Linux"), q("courses")],
            )
            .await?;
        let mut ids: Vec<String> = result["items"]
            .as_array()
            .expect("items array")
            .iter()
            .map(|item| item["id"].as_str().expect("id string").to_owned())
            .collect();
        ids.sort();
        Ok::<Vec<String>, QaError>(ids)
    };

    f.sql(&format!(
        "\n          insert into public.course_templates(id,title,owner_organisation_id) values\n            ({}, 'Fictional company planning', {}),\n            ({}, 'Fictional foreign planning', {});\n          insert into public.course_runs(id,template_id,organisation_id)\n            values ({},{},{});\n          insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n            values ({},{},now()-interval '2 hours',now()-interval '1 hour');\n        ",
        q(&owned_template),
        q(&f.org),
        q(&foreign_template),
        q(&f.otherorg),
        q(&foreign_run),
        q(&foreign_template),
        q(&f.otherorg),
        q(&foreign_session),
        q(&foreign_run),
    ))
    .await?;

    let body_res: Result<(), QaError> = async {
        let mut expected_templates = vec![f.template.clone(), owned_template.clone()];
        expected_templates.sort();
        let company_catalogue = json!({
            "runs": [f.run],
            "sessions": [f.session],
            "templates": expected_templates,
        });
        assert_eq!(catalogue(&f.client).await?, company_catalogue);
        let mut expected_runs = vec![f.run.clone(), f.current.clone()];
        expected_runs.sort();
        assert_eq!(search_courses().await?, expected_runs);

        f.sql(&format!(
            "insert into public.client_organisation_memberships(user_id, organisation_id)\n              values ({}, {})",
            q(&f.client),
            q(&f.otherorg),
        ))
        .await?;
        assert_eq!(
            catalogue(&f.client).await?,
            json!({"runs": [], "sessions": [], "templates": []})
        );
        assert_eq!(search_courses().await?, Vec::<String>::new());

        let mut all_runs = vec![f.run.clone(), foreign_run.clone()];
        all_runs.sort();
        let mut all_sessions = vec![f.session.clone(), foreign_session.clone()];
        all_sessions.sort();
        let mut all_templates = vec![
            f.template.clone(),
            owned_template.clone(),
            foreign_template.clone(),
        ];
        all_templates.sort();
        assert_eq!(
            catalogue(&f.admin).await?,
            json!({
                "runs": all_runs,
                "sessions": all_sessions,
                "templates": all_templates,
            })
        );
        assert_eq!(catalogue(&f.teacher).await?["sessions"], json!([f.session]));
        assert_eq!(
            f.workspace(&f.learner, &f.run).await?["access"]["learner"],
            true
        );
        assert_rejects(f.workspace(&f.learner, &foreign_run).await, "42501");

        f.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()\n              where user_id={} and organisation_id={}",
            q(&f.client),
            q(&f.otherorg),
        ))
        .await?;
        assert_eq!(catalogue(&f.client).await?, company_catalogue);
        Ok(())
    }
    .await;

    let template_del_ids = [owned_template.as_str(), foreign_template.as_str()]
        .into_iter()
        .map(q)
        .collect::<Vec<_>>()
        .join(",");
    let cleanup_res = f
        .sql(&format!(
            "\n              delete from public.course_sessions where id={};\n              delete from public.course_runs where id={};\n              delete from public.course_templates where id in ({template_del_ids});\n              delete from public.client_organisation_memberships\n                where user_id={} and organisation_id={};\n            ",
            q(&foreign_session),
            q(&foreign_run),
            q(&f.client),
            q(&f.otherorg),
        ))
        .await;
    body_res?;
    cleanup_res?;
    Ok(())
}

async fn check_navigation(f: &Fixture) -> Result<(), QaError> {
    let empty = random_uuid();
    f.sql(&format!(
        "insert into public.course_runs(id,template_id,organisation_id)\n            values ({},{},{});\n          insert into private.course_exam_settings(run_id,required)\n            values ({},true)",
        q(&empty),
        q(&f.template),
        q(&f.otherorg),
        q(&f.run),
    ))
    .await?;

    let body_res: Result<(), QaError> = async {
        for (who, course) in [
            (&f.admin, &f.run),
            (&f.teacher, &f.run),
            (&f.learner, &f.run),
            (&f.client, &f.run),
            (&f.admin, &f.current),
            (&f.admin, &empty),
        ] {
            let full = f.workspace(who, course).await?;
            let result = f.navigation(who, course).await?;
            assert_zod_schema("courseWorkspaceNavigationSchema", &result)?;
            let expected_access: Map<String, Value> = result["access"]
                .as_object()
                .expect("access object")
                .keys()
                .map(|role| (role.clone(), full["access"][role].clone()))
                .collect();
            let has_sessions = !full["sessions"]
                .as_array()
                .expect("sessions array")
                .is_empty();
            assert_eq!(
                result,
                json!({
                    "access": Value::Object(expected_access),
                    "lms_enabled": full["lms_enabled"],
                    "ended": full["ended"],
                    "has_sessions": has_sessions,
                    "exam_required": full["exams"]["required"],
                })
            );
            assert!(serde_json::to_string(&result)?.len() < serde_json::to_string(&full)?.len());

            let picker = f.navigation_picker(who, course, false).await?;
            assert_zod_schema("courseWorkspaceNavigationSchema", &picker)?;
            assert_eq!(picker["access"], result["access"]);
            assert_eq!(picker["course"]["id"], *course);
            assert_eq!(picker["course"]["title"], full["title"]);
            let expected_starts_at = full["sessions"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|s| s.get("starts_at"))
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(picker["course"]["starts_at"], expected_starts_at);
            let catalogue = f
                .rpc(
                    who,
                    "my_course_workspaces",
                    &["null".to_owned(), "null".to_owned(), "null".to_owned()],
                )
                .await?;
            let expected_org_name = catalogue["items"]
                .as_array()
                .expect("items array")
                .iter()
                .find(|item| item["id"].as_str() == Some(course.as_str()))
                .map(|item| item["organisation_name"].clone())
                .unwrap_or(Value::Null);
            assert_eq!(picker["course"]["organisation_name"], expected_org_name);
            assert!(
                !picker["course"]
                    .as_object()
                    .expect("course object")
                    .contains_key("syllabus")
            );
        }

        let syllabus = f.navigation_picker(&f.client, &f.run, true).await?;
        assert_zod_schema("courseWorkspaceNavigationSchema", &syllabus)?;
        assert_eq!(
            syllabus["course"]["syllabus"],
            f.workspace(&f.client, &f.run).await?["syllabus"]
        );

        assert_rejects(f.navigation_picker(&f.foreign, &f.run, false).await, "42501");
        assert_rejects(f.navigation_picker(&f.learner, &empty, true).await, "42501");
        assert_rejects(f.navigation(&f.client, &empty).await, "42501");
        assert_rejects(f.navigation(&f.foreign, &f.run).await, "42501");
        assert_rejects(f.navigation(&f.learner, &empty).await, "42501");

        let invoke = |method: &str, headers: &str| {
            let sql_text = format!(
                "\n              set local request.path='/rpc/course_workspace_navigation';\n              set local request.method={};\n              set local request.headers={};\n              select public.require_portal_access();\n              select public.course_workspace_navigation({});",
                q(method),
                q(headers),
                q(&f.run),
            );
            async move { f.actor(&f.learner, &sql_text).await }
        };
        for method in ["GET", "HEAD", "POST"] {
            let raw = invoke(method, "{}").await?;
            let payload: Value = serde_json::from_str(raw.trim())?;
            assert_eq!(payload["access"]["learner"], true);
        }
        let participant_picker = f
            .actor_json(
                &f.learner,
                &format!(
                    "\n              set local request.path='/rpc/course_workspace_navigation';\n              set local request.method='POST';\n              select public.require_portal_access();\n              select public.course_workspace_navigation({},false);",
                    q(&f.run)
                ),
            )
            .await?;
        assert_eq!(participant_picker["course"]["id"], f.run);
        assert_rejects(invoke("DELETE", "{}").await, "42501");
        assert_rejects(
            invoke("GET", "{\"accept-profile\":\"private\"}").await,
            "42501",
        );
        Ok(())
    }
    .await;

    let cleanup_res = f
        .sql(&format!(
            "delete from private.course_exam_settings where run_id={};\n                delete from public.course_runs where id={}",
            q(&f.run),
            q(&empty),
        ))
        .await;
    body_res?;
    cleanup_res?;
    Ok(())
}

async fn check_statistics(f: &Fixture) -> Result<(), QaError> {
    let statistics = |who: &str, course: &str, after: Option<&str>| {
        let who = who.to_owned();
        let course = course.to_owned();
        let after_arg = after.map(q).unwrap_or_else(|| "null".to_owned());
        async move {
            let val = f
                .rpc(&who, "course_statistics", &[q(&course), after_arg])
                .await?;
            assert_zod_schema("courseStatisticsSchema", &val)?;
            Ok::<Value, QaError>(val)
        }
    };
    let filtered = |who: &str, filter: &str, course: &str| {
        let who = who.to_owned();
        let filter = filter.to_owned();
        let course = course.to_owned();
        async move {
            let val = f
                .rpc(
                    &who,
                    "course_statistics_with_attendance_filter",
                    &[q(&course), q(&filter)],
                )
                .await?;
            assert_zod_schema("courseStatisticsSchema", &val)?;
            Ok::<Value, QaError>(val)
        }
    };

    let standard = random_uuid();
    let other_session = random_uuid();
    let scheduled = random_uuid();
    f.sql(&format!(
        "insert into public.course_runs(id,template_id,organisation_id)\n             values ({},{},{}),\n              ({},{},{});\n          insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n            values ({},{},now()+interval '1 hour',now()+interval '2 hours');\n          insert into private.course_attendance(session_id,user_id,state,register_status,staff_note)\n            values ({},{},'attended','present','Fictional internal attendance note'),\n                   ({},{},'absent','excused',''),\n                   ({},{},'reported',null,'');\n          insert into private.course_evaluations(run_id,user_id,rater_role,subject_kind,subject_id,score,comment)\n            values ({},{},'learner','lecturer',{},5,'Fictional feedback text'),\n                   ({},{},'company','lecturer',{},3,'Fictional company feedback');",
        q(&standard),
        q(&f.template),
        q(&f.otherorg),
        q(&scheduled),
        q(&f.template),
        q(&f.org),
        q(&other_session),
        q(&scheduled),
        q(&f.session),
        q(&f.learner),
        q(&f.session),
        q(&f.second),
        q(&f.session),
        q(&f.third),
        q(&f.run),
        q(&f.learner),
        q(&f.teacher),
        q(&f.run),
        q(&f.client),
        q(&f.teacher),
    ))
    .await?;

    let body_res: Result<(), QaError> = async {
        let report = statistics(&f.client, &f.run, None).await?;
        assert_eq!(
            report["totals"],
            json!({"participants":3, "elapsed_sessions":1, "present":1, "absent":0, "excused":1})
        );
        assert_eq!(report["completed"], true);
        assert_eq!(report["premium"], true);
        let lecturers = report["lecturers"].as_array().expect("lecturers array");
        assert_eq!(lecturers.len(), 1);
        assert_eq!(json_as_f64(&lecturers[0]["average"]), Some(4.0));
        assert_eq!(lecturers[0]["count"].as_i64(), Some(2));

        let mut expected_participants = vec![f.learner.clone(), f.second.clone(), f.third.clone()];
        expected_participants.sort();
        let report_participant_ids: Vec<String> = report["participants"]
            .as_array()
            .expect("participants array")
            .iter()
            .map(|p| p["user_id"].as_str().expect("user_id").to_owned())
            .collect();
        assert_eq!(report_participant_ids, expected_participants);
        let third_row = report["participants"]
            .as_array()
            .expect("participants")
            .iter()
            .find(|p| p["user_id"].as_str() == Some(f.third.as_str()))
            .expect("third participant");
        assert_eq!(third_row["present"], 0);
        assert_eq!(report["next_after"], Value::Null);
        assert_eq!(filtered(&f.client, "all", &f.run).await?, report);

        for (filter, expected) in [
            ("unmarked", vec![f.third.clone()]),
            ("excused", vec![f.second.clone()]),
            ("absent", vec![]),
        ] {
            let narrowed = filtered(&f.client, filter, &f.run).await?;
            let narrowed_ids: Vec<String> = narrowed["participants"]
                .as_array()
                .expect("participants")
                .iter()
                .map(|p| p["user_id"].as_str().expect("user_id").to_owned())
                .collect();
            assert_eq!(narrowed_ids, expected);
            assert_eq!(narrowed["totals"], report["totals"]);
            assert_eq!(narrowed["lecturers"], report["lecturers"]);
        }

        assert_rejects(filtered(&f.client, "unknown", &f.run).await, "22023");
        assert_rejects(filtered(&f.client, "unmarked", &standard).await, "42501");
        assert_rejects(filtered(&f.learner, "unmarked", &f.run).await, "42501");

        let after = report["participants"][0]["user_id"]
            .as_str()
            .expect("after user_id");
        let remaining = statistics(&f.client, &f.run, Some(after)).await?;
        assert_eq!(
            remaining["participants"].as_array().expect("participants").as_slice(),
            &report["participants"].as_array().expect("participants")[1..]
        );
        assert_eq!(remaining["totals"], report["totals"]);
        let report_str = serde_json::to_string(&report)?;
        assert!(!report_str.contains("Fictional feedback"));
        assert!(!report_str.contains("Fictional internal attendance note"));
        assert_eq!(
            statistics(&f.client, &scheduled, None).await?["totals"]["elapsed_sessions"],
            0
        );
        assert_eq!(
            statistics(&f.admin, &standard, None).await?["premium"],
            false
        );
        assert_rejects(statistics(&f.client, &standard, None).await, "42501");
        assert_rejects(statistics(&f.teacher, &f.run, None).await, "42501");
        assert_rejects(statistics(&f.learner, &f.run, None).await, "42501");
        assert_rejects(statistics(&f.foreign, &f.run, None).await, "42501");

        f.sql(&format!(
            "update private.company_participant_memberships set status='removed', removed_at=now()\n              where organisation_id={} and user_id={};",
            q(&f.org),
            q(&f.second),
        ))
        .await?;
        let current_company_report = statistics(&f.client, &f.run, None).await?;
        assert_eq!(current_company_report["totals"]["participants"], 2);
        assert_eq!(current_company_report["totals"]["excused"], 0);
        assert_eq!(
            statistics(&f.admin, &f.run, None).await?["totals"]["excused"],
            1
        );
        Ok(())
    }
    .await;

    let cleanup_res = f
        .sql(&format!(
            "update private.company_participant_memberships set status='active', removed_at=null\n                where organisation_id={} and user_id={};\n                delete from private.course_evaluations where run_id={};\n                delete from private.course_attendance where session_id={};\n                delete from public.course_sessions where id={};\n                delete from public.course_runs where id in ({},{});",
            q(&f.org),
            q(&f.second),
            q(&f.run),
            q(&f.session),
            q(&other_session),
            q(&standard),
            q(&scheduled),
        ))
        .await;
    body_res?;
    cleanup_res?;
    Ok(())
}

async fn check_company_roster_and_pdfs(f: &Fixture) -> Result<(), QaError> {
    let completion = random_uuid();
    f.sql(&format!(
        "insert into private.course_completion_records(id, run_id, user_id, snapshot)\n          values ({}, {}, {}, '{{\"participant\":\"Fictional learner\"}}')",
        q(&completion),
        q(&f.run),
        q(&f.third),
    ))
    .await?;

    let course_pdf = |kind: &str, id: &str| {
        let kind = kind.to_owned();
        let id = id.to_owned();
        async move {
            f.rpc(&f.client, "course_document_access", &[q(&kind), q(&id)])
                .await
        }
    };
    let has_third = |rows: &Value| {
        rows.as_array()
            .expect("array")
            .iter()
            .any(|row| row["user_id"].as_str() == Some(f.third.as_str()))
    };

    assert!(has_third(&f.workspace(&f.client, &f.run).await?["roster"]));
    assert_eq!(
        course_pdf("completion", &completion).await?["id"],
        completion
    );

    let body_res: Result<(), QaError> = async {
        f.sql(&format!(
            "update private.company_participant_memberships set status='removed', removed_at=now()\n              where organisation_id={} and user_id={}",
            q(&f.org),
            q(&f.third),
        ))
        .await?;
        assert!(!has_third(&f.workspace(&f.client, &f.run).await?["roster"]));
        assert!(!has_third(
            &f.rpc(&f.client, "course_enrolments", &[q(&f.run)]).await?
        ));
        assert!(!has_third(
            &course_pdf("attendance", &f.run).await?["roster"]
        ));
        assert!(!has_third(
            &f.rpc(&f.client, "course_attendance_summary", &[q(&f.run)])
                .await?["rows"]
        ));
        assert!(!has_third(
            &f.rpc(
                &f.client,
                "course_session_register",
                &[q(&f.run), q(&f.session)]
            )
            .await?["rows"]
        ));
        assert!(!has_third(
            &course_pdf("attendance_session", &f.session).await?["roster"]
        ));
        assert_rejects(
            f.rpc(
                &f.client,
                "save_course_session_attendance",
                &[
                    q(&f.run),
                    q(&f.session),
                    q(&f.third),
                    q("absent"),
                    "null".to_owned(),
                    "null".to_owned(),
                    q(""),
                    q(""),
                    "0".to_owned(),
                ],
            )
            .await,
            "42501",
        );
        assert!(!has_third(&f.workspace(&f.teacher, &f.run).await?["roster"]));
        assert_rejects(course_pdf("completion", &completion).await, "42501");
        assert!(has_third(&f.workspace(&f.admin, &f.run).await?["roster"]));
        Ok(())
    }
    .await;

    let cleanup_res = f
        .sql(&format!(
            "update private.company_participant_memberships set status='active', removed_at=null\n              where organisation_id={} and user_id={};\n              delete from private.course_completion_records where id={}",
            q(&f.org),
            q(&f.third),
            q(&completion),
        ))
        .await;
    body_res?;
    cleanup_res?;
    Ok(())
}

async fn check_import_table_row(f: &Fixture) -> Result<(), QaError> {
    let key = random_uuid();
    let title = "Fictional imported template";
    let title_json = serde_json::to_string(&json!({ "title": title }))?;
    let args = vec![
        q(&key),
        q("course-template"),
        "null".to_owned(),
        q(&title_json),
    ];
    let import_row = |who: &str, input: &[String]| {
        let who = who.to_owned();
        let input = input.to_vec();
        async move { f.rpc(&who, "import_table_row", &input).await }
    };

    let (r1, r2) = tokio::join!(import_row(&f.admin, &args), import_row(&f.admin, &args));
    assert_eq!([r1?, r2?], [json!(true), json!(true)]);
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.course_templates where title={}",
            q(title)
        ))
        .await?,
        "1"
    );
    let mut different_args = args[..3].to_vec();
    different_args.push(q("{\"title\":\"Different template\"}"));
    assert_rejects(import_row(&f.admin, &different_args).await, "PT409");
    assert_rejects(import_row(&f.foreign, &args).await, "42501");
    assert_eq!(
        f.sql(&format!(
            "select count(*) from private.table_import_receipts where row_key={}",
            q(&key)
        ))
        .await?,
        "1"
    );

    let mut retry_prefix = vec![q(&random_uuid())];
    retry_prefix.extend_from_slice(&args[1..3]);
    let mut empty_retry = retry_prefix.clone();
    empty_retry.push(q("{}"));
    assert_rejects(import_row(&f.admin, &empty_retry).await, "22023");

    let mut corrected_retry = retry_prefix;
    corrected_retry.push(q("{\"title\":\"Corrected template\"}"));
    assert_eq!(import_row(&f.admin, &corrected_retry).await?, true);
    assert_eq!(
        f.sql("select has_function_privilege('anon', 'public.import_table_row(uuid,text,uuid,jsonb)', 'execute')")
            .await?,
        "f"
    );
    Ok(())
}

async fn check_enrolment_retry(f: &Fixture) -> Result<(), QaError> {
    let participant_id = f
        .sql(&format!(
            "select luminovia_user_id from public.profiles where id={}",
            q(&f.second)
        ))
        .await?;
    let payload_json = serde_json::to_string(&json!({ "id": participant_id }))?;
    let args = vec![
        q(&random_uuid()),
        q("enrolment"),
        q(&f.current),
        q(&payload_json),
    ];
    let candidates = || async {
        f.rpc(
            &f.client,
            "course_enrolment_candidates",
            &[q(&f.current), q(&participant_id)],
        )
        .await
    };
    assert_eq!(candidates().await?[0]["user_id"], f.second);
    assert_eq!(f.rpc(&f.client, "import_table_row", &args).await?, true);
    assert_eq!(candidates().await?, json!([]));
    assert_eq!(f.rpc(&f.client, "import_table_row", &args).await?, true);
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.audit_events\n          where action='course.enrolment.changed' and resource_id={} and details->>'user_id'={}",
            q(&f.current),
            q(&f.second),
        ))
        .await?,
        "1"
    );
    Ok(())
}

async fn check_preparation_checklist(f: &Fixture) -> Result<(), QaError> {
    let preparation = f
        .action(
            &f.admin,
            "preparation_create",
            json!({
                "label": "Check lab account",
                "client_visible": true,
            }),
            0,
            &f.run,
        )
        .await?["id"]
        .as_str()
        .expect("preparation id")
        .to_owned();
    f.action(
        &f.admin,
        "preparation_create",
        json!({
            "label": "Private teaching note",
            "client_visible": false,
        }),
        0,
        &f.run,
    )
    .await?;
    assert_eq!(
        f.workspace(&f.client, &f.run).await?["preparation"]
            .as_array()
            .expect("preparation")
            .len(),
        1
    );
    assert_eq!(
        f.workspace(&f.learner, &f.run).await?["preparation"]
            .as_array()
            .expect("preparation")
            .len(),
        0
    );
    assert_rejects(
        f.action(
            &f.learner,
            "preparation_toggle",
            json!({"id": preparation, "done": true}),
            1,
            &f.run,
        )
        .await,
        "42501",
    );
    f.action(
        &f.teacher,
        "preparation_toggle",
        json!({"id": preparation, "done": true}),
        1,
        &f.run,
    )
    .await?;
    assert_eq!(
        f.workspace(&f.client, &f.run).await?["preparation"][0]["done"],
        true
    );
    assert_rejects(
        f.action(
            &f.teacher,
            "preparation_toggle",
            json!({"id": preparation, "done": false}),
            1,
            &f.run,
        )
        .await,
        "40001",
    );
    Ok(())
}

async fn check_course_contact(f: &Fixture) -> Result<(), QaError> {
    assert_eq!(
        f.workspace(&f.learner, &f.run).await?["contact"],
        Value::Null
    );
    assert_rejects(
        f.action(
            &f.admin,
            "contact_select",
            json!({"contact_id": f.wrongcontact}),
            0,
            &f.run,
        )
        .await,
        "42501",
    );
    f.action(
        &f.admin,
        "contact_select",
        json!({"contact_id": f.contact}),
        0,
        &f.run,
    )
    .await?;
    let shared = f.workspace(&f.learner, &f.run).await?["contact"].clone();
    assert_eq!(shared["email"], "course@example.invalid");
    assert!(!serde_json::to_string(&shared)?.contains("notes"));
    Ok(())
}

async fn check_materials_and_metadata(f: &Fixture) -> Result<(), QaError> {
    let doc = random_uuid();
    let version_id = random_uuid();
    f.sql(&format!(
        "insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)\n                       values ({}, {}, {}, 'personal', 'material', 'Agreed.pdf', 'application/pdf', 10, 'clean', {});\n            insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)\n            values ({}, {}, {}, {}, 1, 'fictional/agreed.pdf', 'Agreed.pdf', 'application/pdf', 10, 'clean', {});\n            update public.documents\n            set current_version_id={}\n            where id = {};",
        q(&doc),
        q(&f.admin),
        q(&f.admin),
        q(&random_uuid()),
        q(&version_id),
        q(&doc),
        q(&f.admin),
        q(&random_uuid()),
        q(&"a".repeat(64)),
        q(&version_id),
        q(&doc),
    ))
    .await?;

    let resource = f
        .action(
            &f.admin,
            "resource_share",
            json!({
                "version_id": version_id,
                "audience": "participants",
                "category": "material",
            }),
            0,
            &f.run,
        )
        .await?["id"]
        .as_str()
        .expect("resource id")
        .to_owned();

    let material_search =
        |who: &str, course: Option<&str>, search: &str, category: Option<&str>, offset: i64| {
            let who = who.to_owned();
            let args = vec![
                course.map(q).unwrap_or_else(|| "null".to_owned()),
                q(search),
                category.map(q).unwrap_or_else(|| "null".to_owned()),
                offset.to_string(),
            ];
            async move { f.rpc(&who, "search_course_materials", &args).await }
        };

    let learner_results = material_search(&f.learner, None, "AGREED", None, 0).await?;
    let learner_ids: Vec<&str> = learner_results
        .as_array()
        .expect("array")
        .iter()
        .map(|row| row["id"].as_str().expect("id"))
        .collect();
    assert_eq!(learner_ids, vec![resource.as_str()]);
    assert_eq!(
        learner_results,
        json!([{
            "id": resource,
            "course_id": f.run,
            "name": "Agreed.pdf",
            "version": 1,
            "category": "material",
            "audience": "participants",
            "course_title": "Fictional practical Linux",
            "organisation_name": "Fictional course customer",
            "can_upload": false,
            "can_edit_metadata": false,
            "can_read_metadata_history": false,
            "can_reuse": false,
            "metadata": null,
            "metadata_revision": 0,
        }])
    );

    let admin_search = material_search(&f.admin, Some(&f.run), "AGREED", None, 0).await?;
    let teacher_search = material_search(&f.teacher, Some(&f.run), "AGREED", None, 0).await?;
    assert_eq!(admin_search[0]["can_upload"], true);
    assert_eq!(teacher_search[0]["can_upload"], true);
    assert_eq!(teacher_search[0]["organisation_name"], Value::Null);
    assert_eq!(
        admin_search[0]["organisation_name"],
        "Fictional course customer"
    );
    assert_eq!(
        material_search(&f.learner, Some(&f.current), "AGREED", None, 0).await?,
        json!([])
    );
    assert_eq!(
        material_search(&f.learner, Some(&f.run), "%", None, 0).await?,
        json!([])
    );
    assert_eq!(
        material_search(&f.learner, Some(&f.run), "AGREED", Some("report"), 0).await?,
        json!([])
    );
    assert_eq!(
        material_search(&f.learner, Some(&f.run), "AGREED", Some("material"), 1).await?,
        json!([])
    );
    assert_eq!(
        material_search(&f.client, Some(&f.run), "AGREED", None, 0).await?,
        json!([])
    );
    assert_eq!(
        material_search(&f.foreign, None, "AGREED", None, 0).await?,
        json!([])
    );

    let metadata = json!({
        "title": "  Fictional workbook  ",
        "description": "Course handout",
        "subject": "Local storage",
        "licence": "CC BY 4.0",
        "language": "en",
        "tags": ["filesystems"],
    });
    let revise = |who: &str, expected: i64, content: Value, id: &str| {
        let who = who.to_owned();
        let id = id.to_owned();
        async move {
            let content_json = serde_json::to_string(&content)?;
            f.rpc(
                &who,
                "set_course_material_metadata",
                &[
                    q(&id),
                    expected.to_string(),
                    format!("{}::jsonb", q(&content_json)),
                ],
            )
            .await
        }
    };

    assert_eq!(admin_search[0]["can_edit_metadata"], true);
    assert_eq!(teacher_search[0]["can_edit_metadata"], false);
    for who in [&f.learner, &f.teacher, &f.client, &f.foreign] {
        assert_rejects(revise(who, 0, metadata.clone(), &resource).await, "42501");
    }
    let mut dup_tags = metadata.clone();
    dup_tags["tags"] = json!(["Alpha", "alpha"]);
    assert_rejects(revise(&f.admin, 0, dup_tags, &resource).await, "22023");
    assert_eq!(revise(&f.admin, 0, metadata.clone(), &resource).await?, 1);
    assert_eq!(revise(&f.admin, 0, metadata.clone(), &resource).await?, 1);

    let mut meta_a = metadata.clone();
    meta_a["description"] = json!("Edited concurrently A");
    let mut meta_b = metadata.clone();
    meta_b["description"] = json!("Edited concurrently B");
    let (rev_a, rev_b) = tokio::join!(
        revise(&f.admin, 1, meta_a, &resource),
        revise(&f.admin, 1, meta_b, &resource),
    );
    let (ok_count, err_msg) = match (rev_a, rev_b) {
        (Ok(_), Err(e)) | (Err(e), Ok(_)) => (1, e),
        (Ok(_), Ok(_)) => return Err(QaError::new("expected one concurrent revision to fail")),
        (Err(e1), Err(e2)) => return Err(QaError::new(format!("both failed: {e1}; {e2}"))),
    };
    assert_eq!(ok_count, 1);
    assert!(err_msg.matches("PT409"), "expected PT409, got {err_msg}");

    let rows = material_search(&f.learner, Some(&f.run), "FILESYSTEMS", None, 0).await?;
    assert_eq!(rows.as_array().expect("rows").len(), 1);
    let actual_desc = rows[0]["metadata"]["description"]
        .as_str()
        .expect("description");
    assert!(
        actual_desc == "Edited concurrently A" || actual_desc == "Edited concurrently B",
        "unexpected description {actual_desc:?}"
    );
    let mut expected_meta = metadata.clone();
    expected_meta["title"] = json!("Fictional workbook");
    expected_meta["description"] = json!(actual_desc);
    assert_eq!(rows[0]["metadata"], expected_meta);
    assert_eq!(rows[0]["metadata_revision"], 2);
    assert_eq!(
        material_search(&f.foreign, Some(&f.run), "filesystems", None, 0).await?,
        json!([])
    );
    assert_eq!(
        f.sql(&format!(
            "select content->>'description' from private.course_material_metadata_revisions where resource_id={} and revision=1",
            q(&resource)
        ))
        .await?,
        "Course handout"
    );
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.audit_events where resource_id={} and action='course.material_metadata_revised'",
            q(&resource)
        ))
        .await?,
        "2"
    );

    let history = |who: &str, before: &str| {
        let who = who.to_owned();
        let before = before.to_owned();
        let res_id = resource.clone();
        async move {
            f.rpc(
                &who,
                "course_material_metadata_history",
                &[q(&res_id), before],
            )
            .await
        }
    };
    for who in [&f.learner, &f.client, &f.foreign] {
        assert_rejects(history(who, "null").await, "42501");
    }
    assert_eq!(
        history(&f.teacher, "null")
            .await?
            .as_array()
            .expect("history")
            .len(),
        2
    );
    assert_eq!(history(&f.admin, "2").await?[0]["revision"], 1);
    assert_eq!(
        material_search(&f.admin, Some(&f.run), "AGREED", None, 0).await?[0]["can_read_metadata_history"],
        true
    );
    assert_eq!(rows[0]["can_read_metadata_history"], false);

    let mut invalid_review = metadata.clone();
    invalid_review["review_on"] = json!("2027-02-29");
    assert_rejects(
        revise(&f.admin, 2, invalid_review, &resource).await,
        "22023",
    );
    let mut reviewed = metadata.clone();
    reviewed["review_on"] = json!("2028-02-29");
    reviewed["learning_objectives"] = json!("Explain persistent volumes");
    assert_eq!(revise(&f.admin, 2, reviewed.clone(), &resource).await?, 3);
    assert_eq!(
        material_search(&f.learner, Some(&f.run), "persistent volumes", None, 0).await?[0]["id"],
        resource
    );
    let mut older_update = metadata.clone();
    older_update["description"] = json!("Older editor update");
    assert_eq!(revise(&f.admin, 3, older_update, &resource).await?, 4);
    let h_admin = history(&f.admin, "null").await?;
    assert_eq!(h_admin[0]["content"]["review_on"], reviewed["review_on"]);
    assert_eq!(
        h_admin[0]["content"]["learning_objectives"],
        reviewed["learning_objectives"]
    );
    let mut cleared = metadata.clone();
    cleared["review_on"] = json!("");
    cleared["learning_objectives"] = json!("");
    assert_eq!(revise(&f.admin, 4, cleared, &resource).await?, 5);
    let h_cleared = history(&f.admin, "null").await?;
    let h_cleared_obj = h_cleared[0]["content"]
        .as_object()
        .expect("history content object");
    assert!(!h_cleared_obj.contains_key("review_on"));
    assert!(!h_cleared_obj.contains_key("learning_objectives"));

    let competency_framework = random_uuid();
    let competency = json!({
        "id": random_uuid(),
        "code": "VOL-01",
        "title": "Analyse persistent storage",
    });
    let competency_link = json!({
        "id": competency["id"],
        "code": competency["code"],
        "title": competency["title"],
        "framework_id": competency_framework,
        "framework_revision": 1,
    });
    let mut competency_data = metadata.clone();
    competency_data["competencies"] = json!([competency_link]);
    assert_rejects(
        revise(&f.admin, 5, competency_data.clone(), &resource).await,
        "22023",
    );
    let framework_content = serde_json::to_string(&json!({
        "title": "Fictional storage framework",
        "competencies": [competency],
        "levels": [
            {"id": random_uuid(), "title": "Introduced"},
            {"id": random_uuid(), "title": "Ready"},
        ],
    }))?;
    f.sql(&format!(
        "begin;\n              insert into private.lms_competency_frameworks(id,organisation_id,revision)\n                values ({},{},1);\n              insert into private.lms_competency_framework_revisions(framework_id,revision,created_by,content)\n                values ({},1,{},{}::jsonb);\n              insert into private.lms_course_competency_pins(run_id,revision,framework_id,framework_revision,created_by)\n                values ({},1,{},1,{});\n              commit;",
        q(&competency_framework),
        q(&f.org),
        q(&competency_framework),
        q(&f.admin),
        q(&framework_content),
        q(&f.run),
        q(&competency_framework),
        q(&f.admin),
    ))
    .await?;
    assert_eq!(revise(&f.admin, 5, competency_data, &resource).await?, 6);
    assert_eq!(
        material_search(&f.learner, Some(&f.run), "vol-01", None, 0).await?[0]["metadata"]["competencies"],
        json!([competency_link])
    );
    assert_eq!(
        material_search(&f.foreign, Some(&f.run), "vol-01", None, 0).await?,
        json!([])
    );
    assert_eq!(revise(&f.admin, 6, metadata.clone(), &resource).await?, 6);
    let mut forged_link = competency_link.clone();
    forged_link["title"] = json!("Forged");
    let mut forged_comp = metadata.clone();
    forged_comp["competencies"] = json!([forged_link]);
    assert_rejects(revise(&f.admin, 6, forged_comp, &resource).await, "22023");

    let display_mode =
        |who: &str, mode: &str| material_search(who, Some(&f.run), "AGREED", Some(mode), 0);
    let mut master_metadata = metadata.clone();
    master_metadata["library_master"] = json!(true);
    assert_eq!(revise(&f.admin, 6, master_metadata, &resource).await?, 7);
    assert_eq!(display_mode(&f.admin, "master").await?[0]["id"], resource);
    assert_eq!(display_mode(&f.teacher, "master").await?[0]["id"], resource);
    assert_eq!(display_mode(&f.learner, "master").await?, json!([]));

    let mut archived = metadata.clone();
    archived["library_archived"] = json!(true);
    assert_rejects(
        revise(&f.teacher, 7, archived.clone(), &resource).await,
        "42501",
    );
    let mut bad_archived = metadata.clone();
    bad_archived["library_archived"] = json!("true");
    assert_rejects(revise(&f.admin, 7, bad_archived, &resource).await, "22023");

    assert_eq!(revise(&f.admin, 7, archived.clone(), &resource).await?, 8);
    assert_eq!(revise(&f.admin, 7, archived, &resource).await?, 8);
    assert_eq!(display_mode(&f.admin, "master").await?, json!([]));
    assert_eq!(display_mode(&f.admin, "material").await?, json!([]));
    assert_eq!(display_mode(&f.learner, "material").await?, json!([]));
    assert_eq!(display_mode(&f.learner, "archived").await?, json!([]));
    assert_eq!(display_mode(&f.foreign, "archived").await?, json!([]));
    assert_eq!(
        display_mode(&f.teacher, "archived").await?[0]["metadata_revision"],
        8
    );
    assert_eq!(
        display_mode(&f.admin, "archived").await?[0]["metadata"]["library_master"],
        true
    );
    let pinned = f
        .rpc(
            &f.learner,
            "course_document_access",
            &[q("resource"), q(&resource)],
        )
        .await?;
    assert_eq!(pinned["id"], version_id);
    let mut unarchived = metadata.clone();
    unarchived["library_archived"] = json!(false);
    assert_rejects(
        revise(&f.admin, 7, unarchived.clone(), &resource).await,
        "PT409",
    );
    assert_eq!(revise(&f.admin, 8, unarchived, &resource).await?, 9);
    assert_eq!(display_mode(&f.admin, "archived").await?, json!([]));
    assert_eq!(
        display_mode(&f.learner, "material").await?[0]["id"],
        resource
    );
    assert_eq!(display_mode(&f.admin, "master").await?[0]["id"], resource);
    assert_eq!(
        history(&f.admin, "null").await?[1]["content"]["library_archived"],
        true
    );

    let targets = |who: &str| {
        let who = who.to_owned();
        let res_id = resource.clone();
        async move {
            f.rpc(&who, "course_material_reuse_targets", &[q(&res_id), q("")])
                .await
        }
    };
    let reuse = |who: &str, destination: &str| {
        let who = who.to_owned();
        let res_id = resource.clone();
        let dest = destination.to_owned();
        async move {
            f.rpc(
                &who,
                "reuse_course_material",
                &[q(&res_id), q(&dest), "true".to_owned()],
            )
            .await
        }
    };
    let foreign_run = random_uuid();
    f.sql(&format!(
        "insert into public.course_runs(id, template_id, organisation_id)\n              values ({},{},{});",
        q(&foreign_run),
        q(&f.template),
        q(&f.otherorg),
    ))
    .await?;
    assert_eq!(
        material_search(&f.admin, Some(&f.run), "AGREED", None, 0).await?[0]["can_reuse"],
        true
    );
    assert_rejects(targets(&f.teacher).await, "42501");
    assert_rejects(reuse(&f.learner, &f.current).await, "42501");
    assert_rejects(reuse(&f.admin, &foreign_run).await, "42501");
    assert_eq!(
        targets(&f.admin)
            .await?
            .as_array()
            .expect("targets")
            .iter()
            .map(|r| json!([r["id"], r["shared"]]))
            .collect::<Vec<_>>(),
        vec![json!([f.current, false])]
    );

    let (reused_res, retried_res) =
        tokio::join!(reuse(&f.admin, &f.current), reuse(&f.admin, &f.current));
    let reused_val = reused_res?;
    let retried_val = retried_res?;
    assert_eq!(reused_val, retried_val);
    let reused = reused_val.as_str().expect("reused id").to_owned();
    assert_ne!(reused, resource);
    assert_eq!(
        f.workspace(&f.learner, &f.current).await?["resources"][0]["version_id"],
        version_id
    );

    let usage = |who: &str, after: &str| {
        let who = who.to_owned();
        let after = after.to_owned();
        let res_id = resource.clone();
        async move {
            f.rpc(&who, "course_material_usage", &[q(&res_id), after])
                .await
        }
    };
    let use_report = usage(&f.admin, "null").await?;
    let use_items = use_report["items"].as_array().expect("items");
    let use_ids: BTreeSet<&str> = use_items
        .iter()
        .map(|item| item["id"].as_str().expect("id"))
        .collect();
    let expected_use_ids: BTreeSet<&str> =
        [f.run.as_str(), f.current.as_str()].into_iter().collect();
    assert_eq!(use_ids, expected_use_ids);
    assert_eq!(use_report["next"], Value::Null);
    let last_use_id = use_items.last().expect("non-empty items")["id"]
        .as_str()
        .expect("last id");
    assert_eq!(
        usage(&f.admin, &q(last_use_id)).await?,
        json!({"items": [], "next": null})
    );
    for who in [&f.learner, &f.client, &f.foreign] {
        assert_rejects(usage(who, "null").await, "42501");
    }

    let current_search = material_search(&f.admin, Some(&f.current), "AGREED", None, 0).await?;
    assert_eq!(
        current_search[0]["metadata"]["description"],
        metadata["description"]
    );
    assert!(
        !current_search[0]["metadata"]
            .as_object()
            .expect("metadata")
            .contains_key("competencies")
    );
    assert!(
        !current_search[0]["metadata"]
            .as_object()
            .expect("metadata")
            .contains_key("library_master")
    );
    assert_eq!(
        targets(&f.admin)
            .await?
            .as_array()
            .expect("targets")
            .iter()
            .map(|r| json!([r["id"], r["shared"]]))
            .collect::<Vec<_>>(),
        vec![json!([f.current, true])]
    );
    let mut dest_meta = metadata.clone();
    dest_meta["title"] = json!("Destination-only title");
    revise(&f.admin, 1, dest_meta, &reused).await?;
    assert_eq!(
        material_search(&f.admin, Some(&f.run), "AGREED", None, 0).await?[0]["metadata"]["title"],
        "Fictional workbook"
    );
    assert_eq!(reuse(&f.admin, &f.current).await?, reused);
    assert_eq!(
        material_search(&f.admin, Some(&f.current), "AGREED", None, 0).await?[0]["metadata"]["title"],
        "Destination-only title"
    );
    f.action(
        &f.admin,
        "resource_remove",
        json!({ "id": reused }),
        0,
        &f.current,
    )
    .await?;

    let toggle_standard = |enabled: bool| async move {
        let settings = f.rpc(&f.admin, "company_premium_settings", &[]).await?;
        let state = settings
            .as_array()
            .expect("settings array")
            .iter()
            .find(|row| row["organisation_id"].as_str() == Some(f.org.as_str()))
            .expect("org premium row");
        let version = state["version"].as_i64().expect("version");
        f.rpc(
            &f.admin,
            "set_company_premium",
            &[
                q(&f.org),
                enabled.to_string(),
                version.to_string(),
                q(&random_uuid()),
            ],
        )
        .await?;
        Ok::<(), QaError>(())
    };

    toggle_standard(false).await?;
    let std_res: Result<(), QaError> = async {
        let target = random_uuid();
        f.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id)\n                  values ({},{},{})",
            q(&target),
            q(&f.template),
            q(&f.org),
        ))
        .await?;
        assert_eq!(
            material_search(&f.admin, Some(&f.run), "AGREED", None, 0).await?[0]
                ["can_edit_metadata"],
            true
        );
        let mut std_meta = metadata.clone();
        std_meta["title"] = json!("Standard workbook");
        assert_eq!(revise(&f.admin, 9, std_meta, &resource).await?, 10);
        assert_eq!(
            history(&f.admin, "null").await?[0]["content"]["competencies"],
            json!([competency_link])
        );
        let mut clear_comp = metadata.clone();
        clear_comp["competencies"] = json!([]);
        assert_rejects(revise(&f.admin, 10, clear_comp, &resource).await, "42501");
        assert_rejects(reuse(&f.admin, &foreign_run).await, "42501");
        assert!(
            targets(&f.admin)
                .await?
                .as_array()
                .expect("targets")
                .iter()
                .any(|row| row["id"].as_str() == Some(target.as_str()))
        );
        let linked = reuse(&f.admin, &target)
            .await?
            .as_str()
            .expect("linked id")
            .to_owned();
        assert_eq!(
            f.workspace(&f.admin, &target).await?["resources"][0]["version_id"],
            version_id
        );
        let target_search = material_search(&f.admin, Some(&target), "AGREED", None, 0).await?;
        assert!(
            !target_search[0]["metadata"]
                .as_object()
                .expect("metadata")
                .contains_key("competencies")
        );
        assert_eq!(target_search[0]["metadata"]["title"], "Standard workbook");
        f.action(
            &f.admin,
            "resource_remove",
            json!({ "id": linked }),
            0,
            &target,
        )
        .await?;
        Ok(())
    }
    .await;
    let restore_res = toggle_standard(true).await;
    std_res?;
    restore_res?;

    f.actor(
        &f.learner,
        "set local request.path='/rpc/search_course_materials';\n              set local request.method='POST';select public.require_portal_access()",
    )
    .await?;
    assert_eq!(
        f.workspace(&f.client, &f.run).await?["resources"]
            .as_array()
            .expect("resources")
            .len(),
        0
    );
    assert_eq!(
        f.workspace(&f.learner, &f.run).await?["resources"][0]["version_id"],
        version_id
    );
    assert_eq!(
        f.actor(
            &f.learner,
            &format!("select count(*) from public.documents where id={}", q(&doc))
        )
        .await?,
        "0"
    );
    assert_eq!(
        f.rpc(
            &f.learner,
            "course_document_access",
            &[q("resource"), q(&resource)]
        )
        .await?["id"],
        version_id
    );
    assert_rejects(
        f.rpc(
            &f.client,
            "course_document_access",
            &[q("resource"), q(&resource)],
        )
        .await,
        "42501",
    );
    f.action(
        &f.learner,
        "resource_acknowledge",
        json!({"id": resource}),
        0,
        &f.run,
    )
    .await?;
    assert_eq!(
        f.workspace(&f.learner, &f.run).await?["resources"][0]["acknowledged"],
        true
    );
    f.action(
        &f.admin,
        "resource_remove",
        json!({"id": resource}),
        0,
        &f.run,
    )
    .await?;
    let acknowledged_plan = f
        .rpc(&f.admin, "deletion_preview", &[q("document"), q(&doc)])
        .await?;
    assert_eq!(acknowledged_plan["can_confirm"], false);
    assert!(
        acknowledged_plan["blockers"]
            .as_array()
            .expect("blockers")
            .iter()
            .any(|b| b["kind"] == "private.course_resources")
    );
    assert_eq!(
        material_search(&f.learner, None, "AGREED", None, 0).await?,
        json!([])
    );
    assert_eq!(
        material_search(&f.learner, Some(&f.run), "filesystems", None, 0).await?,
        json!([])
    );
    assert_rejects(revise(&f.admin, 2, metadata, &resource).await, "42501");
    assert_rejects(
        f.rpc(
            &f.learner,
            "course_document_access",
            &[q("resource"), q(&resource)],
        )
        .await,
        "42501",
    );
    Ok(())
}

#[derive(Clone)]
struct MaterialSeed {
    document: String,
    version: String,
    object_path: String,
    sha256: String,
}

async fn check_course_files_authority(f: &Fixture) -> Result<(), QaError> {
    let manager = random_uuid();
    let other_client = random_uuid();
    let company_peer = random_uuid();
    f.sql(&format!(
        "insert into auth.users(id,email) values\n                    ({},{}),\n                    ({},{}),\n                    ({},{});\n                   insert into public.user_roles(user_id,role) values\n                    ({},'management'),({},'client'),({},'client');\n                   insert into public.client_organisation_memberships(user_id,organisation_id)\n                    values ({},{}),({},{});",
        q(&manager),
        q(&format!("{manager}@example.invalid")),
        q(&other_client),
        q(&format!("{other_client}@example.invalid")),
        q(&company_peer),
        q(&format!("{company_peer}@example.invalid")),
        q(&manager),
        q(&other_client),
        q(&company_peer),
        q(&other_client),
        q(&f.otherorg),
        q(&company_peer),
        q(&f.org),
    ))
    .await?;

    let add_material = |owner: &str, name: &str| {
        let owner = owner.to_owned();
        let name = name.to_owned();
        async move {
            let document = random_uuid();
            let version = random_uuid();
            let object_path = format!("fictional/{name}");
            let sha256 = "a".repeat(64);
            f.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n                       values ({},{},{},'personal','material',{},'application/pdf',10,'clean',{});\n                       insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n                       values ({},{},{},{},1,{},{},'application/pdf',10,'clean',{});\n                       update public.documents set current_version_id={} where id={};",
                q(&document),
                q(&owner),
                q(&owner),
                q(&name),
                q(&random_uuid()),
                q(&version),
                q(&document),
                q(&owner),
                q(&random_uuid()),
                q(&object_path),
                q(&name),
                q(&sha256),
                q(&version),
                q(&document),
            ))
            .await?;
            Ok::<MaterialSeed, QaError>(MaterialSeed {
                document,
                version,
                object_path,
                sha256,
            })
        }
    };
    let share =
        |who: &str, material: &MaterialSeed, audience: &str, category: &str, course: &str| {
            let who = who.to_owned();
            let version = material.version.clone();
            let audience = audience.to_owned();
            let category = category.to_owned();
            let course = course.to_owned();
            async move {
                let res = f
                    .action(
                        &who,
                        "resource_share",
                        json!({"version_id": version, "audience": audience, "category": category}),
                        0,
                        &course,
                    )
                    .await?;
                Ok::<String, QaError>(res["id"].as_str().expect("share id").to_owned())
            }
        };
    let remove = |who: &str, id: &str, course: &str| {
        let who = who.to_owned();
        let id = id.to_owned();
        let course = course.to_owned();
        async move {
            f.action(&who, "resource_remove", json!({"id": id}), 0, &course)
                .await
        }
    };
    let download = |who: &str, id: &str| {
        let who = who.to_owned();
        let id = id.to_owned();
        async move {
            f.rpc(&who, "course_document_access", &[q("resource"), q(&id)])
                .await
        }
    };
    let deletion_plan = |who: &str, document: &str| {
        let who = who.to_owned();
        let document = document.to_owned();
        async move {
            f.rpc(&who, "deletion_preview", &[q("document"), q(&document)])
                .await
        }
    };
    let confirm_deletion = |who: &str, plan: &Value| {
        let who = who.to_owned();
        let plan_id = plan["plan_id"].as_str().expect("plan_id").to_owned();
        async move {
            f.rpc(
                &who,
                "deletion_confirm",
                &[q(&plan_id), q(&random_uuid()), q("DELETE")],
            )
            .await
        }
    };

    let staff_file = add_material(&f.admin, "Staff.pdf").await?;
    let lecturer_file = add_material(&f.teacher, "Lecturer.pdf").await?;
    let company_file = add_material(&f.client, "Company.pdf").await?;
    let staff_link = share(&f.admin, &staff_file, "all", "material", &f.run).await?;
    let staff_private_link = share(&f.admin, &staff_file, "staff", "material", &f.run).await?;
    let participant_link = share(&f.admin, &staff_file, "participants", "material", &f.run).await?;
    let lecturer_link = share(&f.teacher, &lecturer_file, "all", "material", &f.run).await?;
    let client_report = share(&f.teacher, &lecturer_file, "client", "report", &f.run).await?;
    let company_link = share(&f.client, &company_file, "all", "material", &f.run).await?;
    let company_material_name = "Fictional-company-course-material.pdf";
    let company_material = add_material(&f.client, company_material_name).await?;
    let company_staff = share(&f.client, &company_material, "staff", "material", &f.run).await?;
    let company_participants = share(
        &f.client,
        &company_material,
        "participants",
        "material",
        &f.run,
    )
    .await?;
    let company_other_course = share(
        &f.client,
        &company_material,
        "participants",
        "material",
        &f.current,
    )
    .await?;
    let company_report_name = "Fictional-company-report.pdf";
    let company_report_file = add_material(&f.client, company_report_name).await?;
    let company_report = share(&f.client, &company_report_file, "staff", "report", &f.run).await?;

    assert_rejects(
        share(&f.teacher, &company_file, "staff", "material", &f.run).await,
        "42501",
    );
    assert_rejects(
        share(&f.client, &lecturer_file, "staff", "material", &f.run).await,
        "42501",
    );
    assert_rejects(
        share(&f.learner, &lecturer_file, "staff", "material", &f.run).await,
        "42501",
    );

    let find_by_id = |arr: &Value, id: &str| -> Value {
        arr.as_array()
            .expect("array")
            .iter()
            .find(|row| row["id"].as_str() == Some(id))
            .cloned()
            .expect("row by id")
    };
    let filter_by_id = |arr: &Value, id: &str| -> Vec<Value> {
        arr.as_array()
            .expect("array")
            .iter()
            .filter(|row| row["id"].as_str() == Some(id))
            .cloned()
            .collect()
    };

    let teaching_view = f.workspace(&f.teacher, &f.run).await?["resources"].clone();
    assert_eq!(find_by_id(&teaching_view, &staff_link)["can_remove"], false);
    assert_eq!(
        find_by_id(&teaching_view, &company_link)["ownership_kind"],
        "company"
    );
    assert_eq!(
        find_by_id(&teaching_view, &lecturer_link)["can_remove"],
        true
    );

    let company_view = f.workspace(&f.client, &f.run).await?["resources"].clone();
    for link in [&staff_link, &lecturer_link, &client_report, &company_link] {
        assert_eq!(find_by_id(&company_view, link)["can_remove"], true);
    }
    assert_eq!(filter_by_id(&company_view, &company_link).len(), 1);
    assert!(
        find_by_id(&company_view, &company_link)
            .get("can_download")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    );

    let peer_view = f.workspace(&company_peer, &f.run).await?["resources"].clone();
    for (id, audience, name, category) in [
        (&company_staff, "staff", company_material_name, "material"),
        (
            &company_participants,
            "participants",
            company_material_name,
            "material",
        ),
        (&company_report, "staff", company_report_name, "report"),
    ] {
        let management_row = json!({
            "id": id,
            "name": name,
            "version_id": null,
            "sha256": null,
            "version": 1,
            "category": category,
            "audience": audience,
            "acknowledged": false,
            "ownership_kind": "company",
            "can_download": false,
            "can_remove": true,
        });
        assert_eq!(
            filter_by_id(&company_view, id),
            vec![management_row.clone()]
        );
        assert_eq!(filter_by_id(&peer_view, id), vec![management_row]);
        assert_rejects(download(&f.client, id).await, "42501");
        assert_rejects(download(&company_peer, id).await, "42501");
        assert_rejects(remove(&other_client, id, &f.run).await, "42501");
        assert_rejects(remove(&company_peer, id, &f.current).await, "42501");
        assert_rejects(remove(&f.teacher, id, &f.run).await, "42501");
        assert_rejects(
            f.action(
                &f.client,
                "resource_acknowledge",
                json!({"id": id}),
                0,
                &f.run,
            )
            .await,
            "42501",
        );
    }

    assert!(filter_by_id(&company_view, &company_other_course).is_empty());
    assert_rejects(
        deletion_plan(&company_peer, &company_material.document).await,
        "42501",
    );
    assert_eq!(
        f.rpc(
            &company_peer,
            "search_course_materials",
            &[
                q(&f.run),
                q(company_material_name),
                "null".to_owned(),
                "0".to_owned()
            ],
        )
        .await?,
        json!([])
    );

    let learner_view = f.workspace(&f.learner, &f.run).await?["resources"].clone();
    assert_eq!(
        find_by_id(&learner_view, &company_link)["can_remove"],
        false
    );
    assert!(
        !learner_view
            .as_array()
            .expect("learner_view")
            .iter()
            .any(|row| {
                let id = row["id"].as_str();
                id == Some(company_staff.as_str()) || id == Some(company_report.as_str())
            })
    );
    assert_eq!(filter_by_id(&learner_view, &company_participants).len(), 1);
    assert_eq!(
        find_by_id(&learner_view, &company_participants)["version_id"],
        company_material.version
    );
    assert_eq!(
        download(&f.learner, &company_participants).await?["id"],
        company_material.version
    );
    assert_rejects(download(&f.learner, &company_staff).await, "42501");
    assert_rejects(
        remove(&f.learner, &company_participants, &f.run).await,
        "42501",
    );

    f.sql(&format!(
        "insert into public.user_roles(user_id,role) values({},'client');\n            insert into public.client_organisation_memberships(user_id,organisation_id)\n            values({},{});",
        q(&f.learner),
        q(&f.learner),
        q(&f.org),
    ))
    .await?;
    let mixed_rows = filter_by_id(
        &f.workspace(&f.learner, &f.run).await?["resources"],
        &company_participants,
    );
    assert_eq!(mixed_rows.len(), 1);
    assert_eq!(mixed_rows[0]["version_id"], company_material.version);
    assert!(
        mixed_rows[0]
            .get("can_download")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    );
    f.sql(&format!(
        "update public.client_organisation_memberships set removed_at=now()\n            where user_id={} and organisation_id={};\n            delete from public.user_roles where user_id={} and role='client';",
        q(&f.learner),
        q(&f.org),
        q(&f.learner),
    ))
    .await?;

    let manager_view = f.workspace(&manager, &f.run).await?["resources"].clone();
    for link in [
        &staff_link,
        &staff_private_link,
        &participant_link,
        &lecturer_link,
        &client_report,
        &company_link,
    ] {
        assert_eq!(find_by_id(&manager_view, link)["can_remove"], true);
    }

    for (who, id, material) in [
        (&f.teacher, &company_link, &company_file),
        (&f.client, &staff_link, &staff_file),
        (&f.client, &client_report, &lecturer_file),
        (&f.learner, &lecturer_link, &lecturer_file),
        (&manager, &staff_private_link, &staff_file),
    ] {
        let receipt = download(who, id).await?;
        assert_eq!(receipt["id"], material.version);
        assert_eq!(receipt["object_path"], material.object_path);
        assert_eq!(receipt["sha256"], material.sha256);
    }
    for id in [&staff_private_link, &participant_link] {
        assert!(filter_by_id(&company_view, id).is_empty());
        assert_rejects(remove(&f.client, id, &f.run).await, "42501");
        assert_rejects(download(&f.client, id).await, "42501");
    }
    assert_rejects(f.workspace(&other_client, &f.run).await, "42501");
    assert_rejects(remove(&other_client, &staff_link, &f.run).await, "42501");
    assert_rejects(download(&other_client, &staff_link).await, "42501");
    assert_rejects(remove(&f.client, &staff_link, &f.current).await, "42501");
    for id in [&staff_link, &company_link] {
        assert_rejects(remove(&f.teacher, id, &f.run).await, "42501");
    }
    assert_rejects(remove(&f.learner, &lecturer_link, &f.run).await, "42501");
    assert_rejects(
        f.sql(&format!(
            "update private.course_resources set ownership_kind='lecturer' where id={}",
            q(&company_link)
        ))
        .await,
        "42501",
    );

    f.sql(&format!(
        "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
        q(&f.client),
        q(&f.org),
    ))
    .await?;
    assert_rejects(remove(&f.client, &staff_link, &f.run).await, "42501");
    assert_rejects(download(&f.client, &staff_link).await, "42501");
    assert_rejects(remove(&f.client, &company_staff, &f.run).await, "42501");
    f.sql(&format!(
        "update public.client_organisation_memberships set removed_at=null where user_id={} and organisation_id={}",
        q(&f.client),
        q(&f.org),
    ))
    .await?;

    let company_premium_version = || async {
        let settings = f.rpc(&f.admin, "company_premium_settings", &[]).await?;
        let row = settings
            .as_array()
            .expect("settings")
            .iter()
            .find(|r| r["organisation_id"].as_str() == Some(f.org.as_str()))
            .expect("org row");
        Ok::<i64, QaError>(row["version"].as_i64().expect("version"))
    };
    f.rpc(
        &f.admin,
        "set_company_premium",
        &[
            q(&f.org),
            "false".to_owned(),
            company_premium_version().await?.to_string(),
            q(&random_uuid()),
        ],
    )
    .await?;
    assert_eq!(
        share(&f.teacher, &lecturer_file, "all", "material", &f.run).await?,
        lecturer_link
    );
    assert_eq!(
        download(&f.learner, &lecturer_link).await?["id"],
        lecturer_file.version
    );
    assert_rejects(download(&f.client, &client_report).await, "42501");
    assert_rejects(
        share(&f.learner, &lecturer_file, "staff", "material", &f.run).await,
        "42501",
    );
    assert_rejects(remove(&f.client, &client_report, &f.run).await, "42501");
    assert_rejects(remove(&f.teacher, &company_link, &f.run).await, "42501");
    remove(&f.client, &company_link, &f.run).await?;
    assert_eq!(
        share(&f.client, &company_file, "all", "material", &f.run).await?,
        company_link
    );
    let standard_workspace = f.workspace(&company_peer, &f.run).await?;
    let standard_view = &standard_workspace["resources"];
    assert_eq!(
        f.browser_workspace(&company_peer, &f.run).await?,
        standard_workspace
    );
    assert_eq!(
        find_by_id(standard_view, &company_staff)["can_download"],
        false
    );
    assert_eq!(
        find_by_id(standard_view, &company_participants)["can_remove"],
        true
    );
    assert!(filter_by_id(standard_view, &company_report).is_empty());
    assert_rejects(
        remove(&company_peer, &company_report, &f.run).await,
        "42501",
    );
    remove(&company_peer, &company_staff, &f.run).await?;
    assert!(
        filter_by_id(
            &f.workspace(&company_peer, &f.run).await?["resources"],
            &company_staff
        )
        .is_empty()
    );
    f.rpc(
        &f.admin,
        "set_company_premium",
        &[
            q(&f.org),
            "true".to_owned(),
            company_premium_version().await?.to_string(),
            q(&random_uuid()),
        ],
    )
    .await?;

    assert_eq!(
        find_by_id(
            &f.workspace(&company_peer, &f.run).await?["resources"],
            &company_report
        )["can_download"],
        false
    );
    remove(&company_peer, &company_report, &f.run).await?;
    assert!(
        filter_by_id(
            &f.workspace(&company_peer, &f.run).await?["resources"],
            &company_report
        )
        .is_empty()
    );
    remove(&company_peer, &company_participants, &f.run).await?;
    assert_rejects(download(&f.learner, &company_participants).await, "42501");
    assert_eq!(
        download(&f.learner, &company_other_course).await?["id"],
        company_material.version
    );
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.documents where id = {} and deleted_at is null",
            q(&company_material.document)
        ))
        .await?,
        "1"
    );
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.audit_events where action = 'course.resource_remove'\n            and resource_id in ({},{},{}) and actor_id = {}",
            q(&company_staff),
            q(&company_participants),
            q(&company_report),
            q(&company_peer),
        ))
        .await?,
        "3"
    );

    remove(&company_peer, &company_other_course, &f.current).await?;
    remove(&f.teacher, &lecturer_link, &f.run).await?;
    let active_report_plan = deletion_plan(&f.teacher, &lecturer_file.document).await?;
    assert_eq!(active_report_plan["can_confirm"], false);
    assert!(
        active_report_plan["blockers"]
            .as_array()
            .expect("blockers")
            .iter()
            .any(|b| b["kind"] == "private.course_resources")
    );
    remove(&f.client, &client_report, &f.run).await?;
    remove(&f.client, &staff_link, &f.run).await?;
    remove(&f.client, &company_link, &f.run).await?;
    assert_eq!(
        share(&f.client, &company_file, "all", "material", &f.run).await?,
        company_link
    );
    assert_eq!(
        find_by_id(
            &f.workspace(&f.client, &f.run).await?["resources"],
            &company_link
        )["ownership_kind"],
        "company"
    );
    remove(&f.client, &company_link, &f.run).await?;
    remove(&manager, &staff_private_link, &f.run).await?;
    remove(&f.admin, &participant_link, &f.run).await?;
    assert_rejects(remove(&f.client, &staff_link, &f.run).await, "42501");
    assert_rejects(download(&f.client, &staff_link).await, "42501");
    assert_rejects(download(&f.learner, &lecturer_link).await, "42501");
    assert_eq!(
        f.workspace(&f.learner, &f.run).await?["resources"],
        json!([])
    );
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.documents where id = {}",
            q(&lecturer_file.document)
        ))
        .await?,
        "1"
    );
    assert_rejects(
        deletion_plan(&f.client, &lecturer_file.document).await,
        "42501",
    );
    assert_rejects(
        deletion_plan(&f.admin, &lecturer_file.document).await,
        "42501",
    );

    let own_plan = deletion_plan(&f.teacher, &lecturer_file.document).await?;
    assert_eq!(own_plan["can_confirm"], true);
    assert_eq!(own_plan["counts"]["private.course_resources"], 2);
    assert_rejects(
        confirm_deletion(&f.teacher, &active_report_plan).await,
        "40001",
    );
    let own_company_plan = deletion_plan(&f.client, &company_file.document).await?;
    assert_eq!(own_company_plan["can_confirm"], true);
    assert_eq!(own_company_plan["counts"]["private.course_resources"], 1);
    let operation = confirm_deletion(&f.teacher, &own_plan).await?;
    assert_rejects(
        share(&f.teacher, &lecturer_file, "all", "material", &f.run).await,
        "42501",
    );
    let operation_id = operation["operation_id"].as_str().expect("operation_id");
    let execution = f
        .rpc(&f.teacher, "deletion_execution", &[q(operation_id)])
        .await?;
    let permit_id = execution["permit_id"].as_str().expect("permit_id");
    f.sql(&format!(
        "begin;set local role service_role;set local request.jwt.claims='{{\"role\":\"service_role\"}}';\n                   select public._deletion_apply({},{});commit;",
        q(operation_id),
        q(permit_id),
    ))
    .await?;
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.documents where id = {}",
            q(&lecturer_file.document)
        ))
        .await?,
        "0"
    );
    assert_eq!(
        f.sql(&format!(
            "select count(*) from private.course_resources where id in ({},{})",
            q(&lecturer_link),
            q(&client_report),
        ))
        .await?,
        "0"
    );
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.documents where id = {}",
            q(&company_file.document)
        ))
        .await?,
        "1"
    );
    assert_eq!(
        f.sql(&format!(
            "select count(*) from public.audit_events where action = 'course.resource_remove' and resource_id = {}",
            q(&client_report)
        ))
        .await?,
        "1"
    );

    let attendance_file = add_material(&f.teacher, "Retained-attendance.pdf").await?;
    let attendance_link = share(&f.teacher, &attendance_file, "staff", "material", &f.run).await?;
    f.sql(&format!(
        "insert into private.course_attendance_evidence(session_id,resource_id,version_id,attached_by)\n                   values ({},{},{},{})",
        q(&f.session),
        q(&attendance_link),
        q(&attendance_file.version),
        q(&f.teacher),
    ))
    .await?;
    for who in [&f.admin, &manager, &f.teacher] {
        assert_eq!(
            find_by_id(
                &f.workspace(who, &f.run).await?["resources"],
                &attendance_link
            )["can_remove"],
            false
        );
        assert_rejects(remove(who, &attendance_link, &f.run).await, "23503");
    }
    let attendance_plan = deletion_plan(&f.teacher, &attendance_file.document).await?;
    assert_eq!(attendance_plan["can_confirm"], false);
    assert!(
        attendance_plan["blockers"]
            .as_array()
            .expect("blockers")
            .iter()
            .any(|b| b["kind"] == "private.course_attendance_evidence")
    );
    assert_eq!(
        download(&f.teacher, &attendance_link).await?["id"],
        attendance_file.version
    );

    let company_evidence_file = add_material(&f.client, "Retained-company-attendance.pdf").await?;
    let company_evidence = share(
        &f.client,
        &company_evidence_file,
        "staff",
        "material",
        &f.run,
    )
    .await?;
    f.sql(&format!(
        "insert into private.course_attendance_evidence(session_id,resource_id,version_id,attached_by)\n                   values ({},{},{},{})",
        q(&f.session),
        q(&company_evidence),
        q(&company_evidence_file.version),
        q(&f.teacher),
    ))
    .await?;
    assert!(
        filter_by_id(
            &f.workspace(&company_peer, &f.run).await?["resources"],
            &company_evidence
        )
        .is_empty()
    );
    assert_rejects(
        remove(&company_peer, &company_evidence, &f.run).await,
        "42501",
    );
    Ok(())
}

async fn check_notebook_and_qa(f: &Fixture) -> Result<(), QaError> {
    f.action(
        &f.learner,
        "notebook",
        json!({"body": "My private draft"}),
        0,
        &f.run,
    )
    .await?;
    assert_eq!(
        f.workspace(&f.learner, &f.run).await?["notebook"]["body"],
        "My private draft"
    );
    assert_eq!(f.workspace(&f.admin, &f.run).await?["notebook"]["body"], "");
    let question = f
        .action(
            &f.learner,
            "question",
            json!({"body": "How do permissions work?"}),
            0,
            &f.run,
        )
        .await?["id"]
        .as_str()
        .expect("question id")
        .to_owned();
    f.action(
        &f.teacher,
        "answer",
        json!({"id": question, "answer": "Use least privilege."}),
        1,
        &f.run,
    )
    .await?;
    assert_eq!(
        f.workspace(&f.second, &f.run).await?["questions"][0]["answer"],
        "Use least privilege."
    );
    assert_eq!(
        f.workspace(&f.client, &f.run).await?["questions"]
            .as_array()
            .expect("questions")
            .len(),
        0
    );

    let read_questions = |who: &str, extra_args: &[String]| {
        let who = who.to_owned();
        let mut args = vec![q(&f.run)];
        args.extend_from_slice(extra_args);
        async move {
            let val = f.rpc(&who, "course_questions", &args).await?;
            assert_zod_schema("courseQuestionPage", &val)?;
            Ok::<Value, QaError>(val)
        }
    };
    let exact = read_questions(
        &f.learner,
        &["null".to_owned(), "null".to_owned(), q(&question)],
    )
    .await?;
    assert_eq!(exact["can_answer"], false);
    assert_eq!(exact["items"][0]["answer"], "Use least privilege.");
    assert_eq!(exact["items"][0]["version"], 2);
    assert_eq!(
        sorted_keys(&exact["items"][0]),
        vec!["answer", "body", "created_at", "id", "version"]
    );
    assert_eq!(read_questions(&f.teacher, &[]).await?["can_answer"], true);
    assert_rejects(read_questions(&f.client, &[]).await, "42501");
    assert_rejects(read_questions(&f.foreign, &[]).await, "42501");
    assert_rejects(
        f.action(
            &f.learner,
            "answer",
            json!({"id": question, "answer": "Unauthorised"}),
            2,
            &f.run,
        )
        .await,
        "42501",
    );
    assert_rejects_any(
        f.action(
            &f.teacher,
            "answer",
            json!({"id": question, "answer": "Stale"}),
            1,
            &f.run,
        )
        .await,
        &["40001", "PT409"],
    );
    assert_rejects(
        read_questions(&f.learner, &["now()".to_owned()]).await,
        "22023",
    );

    let inbox = f.rpc(&f.learner, "notification_inbox", &[]).await?;
    let answer_notif = inbox["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["kind"] == "course_answer")
        .expect("course_answer notification");
    assert_eq!(
        answer_notif["href"],
        format!(
            "/courses/{}/workspace?question={question}#course-learning",
            f.run
        )
    );

    f.sql(&format!(
        "insert into private.course_questions(run_id,author_id,body,created_at)\n                select {},{},'Fictional page question '||n,now() from generate_series(1,55) n",
        q(&f.run),
        q(&f.learner),
    ))
    .await?;
    let first = read_questions(&f.learner, &[]).await?;
    assert_eq!(first["items"].as_array().expect("items").len(), 50);
    assert!(first["next_cursor"].is_object());
    let cursor_at = first["next_cursor"]["at"].as_str().expect("cursor at");
    let cursor_id = first["next_cursor"]["id"].as_str().expect("cursor id");
    let next = read_questions(&f.learner, &[q(cursor_at), q(cursor_id)]).await?;
    assert_eq!(next["items"].as_array().expect("items").len(), 6);
    assert_eq!(next["next_cursor"], Value::Null);
    let mut unique_ids = BTreeSet::new();
    for item in first["items"]
        .as_array()
        .expect("items")
        .iter()
        .chain(next["items"].as_array().expect("items").iter())
    {
        unique_ids.insert(item["id"].as_str().expect("id").to_owned());
    }
    assert_eq!(unique_ids.len(), 56);
    assert_eq!(
        read_questions(
            &f.learner,
            &["null".to_owned(), "null".to_owned(), q(&question)]
        )
        .await?["items"][0]["id"],
        question
    );
    assert_eq!(
        f.sql("select has_function_privilege('anon','public.course_questions(uuid,timestamptz,uuid,uuid)','execute')")
            .await?,
        "f"
    );

    let question_request = |method: &str, headers: &str| {
        let sql_text = format!(
            "\n                set local request.path='/rpc/course_questions';\n                set local request.method={};\n                set local request.headers={};\n                select public.require_portal_access();\n                select jsonb_array_length(public.course_questions({})->'items');",
            q(method),
            q(headers),
            q(&f.run),
        );
        async move { f.actor(&f.learner, &sql_text).await }
    };
    assert_eq!(question_request("GET", "{}").await?, "50");
    assert_rejects(question_request("DELETE", "{}").await, "42501");
    assert_rejects(
        question_request("GET", "{\"accept-profile\":\"private\"}").await,
        "42501",
    );
    Ok(())
}

async fn check_attendance_checkin(f: &Fixture) -> Result<(), QaError> {
    f.action(
        &f.learner,
        "attendance_report",
        json!({"session_id": f.current_session}),
        0,
        &f.current,
    )
    .await?;
    assert_eq!(
        f.workspace(&f.learner, &f.current).await?["sessions"][0]["attendance"],
        "reported"
    );
    assert_rejects(
        f.action(
            &f.learner,
            "attendance_report",
            json!({"session_id": f.session}),
            0,
            &f.run,
        )
        .await,
        "22023",
    );
    assert_rejects(
        f.action(
            &f.learner,
            "attendance_verify",
            json!({
                "session_id": f.session,
                "user_id": f.learner,
                "state": "attended",
                "minutes": 60,
                "reason": "Self approval",
            }),
            0,
            &f.run,
        )
        .await,
        "42501",
    );
    f.action(
        &f.teacher,
        "attendance_verify",
        json!({
            "session_id": f.session,
            "user_id": f.learner,
            "state": "absent",
            "minutes": 0,
            "reason": "Initial roll call",
        }),
        0,
        &f.run,
    )
    .await?;
    f.action(
        &f.teacher,
        "attendance_verify",
        json!({
            "session_id": f.session,
            "user_id": f.learner,
            "state": "attended",
            "minutes": 60,
            "reason": "Corrected after signed register check",
        }),
        1,
        &f.run,
    )
    .await?;
    let state = f.workspace(&f.teacher, &f.run).await?;
    assert_eq!(
        state["attendance_history"]
            .as_array()
            .expect("attendance_history")
            .len(),
        2
    );
    let learner_roster = state["roster"]
        .as_array()
        .expect("roster")
        .iter()
        .find(|r| r["user_id"].as_str() == Some(f.learner.as_str()))
        .expect("learner roster row");
    assert_eq!(learner_roster["sessions"][0]["version"], 2);
    assert_eq!(
        f.workspace(&f.client, &f.run).await?["attendance_history"]
            .as_array()
            .expect("attendance_history")
            .len(),
        0
    );
    Ok(())
}

async fn check_browser_compact_projection(f: &Fixture) -> Result<(), QaError> {
    let sort_roster = |roster: &Value| -> Vec<Value> {
        let mut rows = roster.as_array().expect("roster array").clone();
        rows.sort_by(|a, b| {
            a["user_id"]
                .as_str()
                .expect("user_id")
                .cmp(b["user_id"].as_str().expect("user_id"))
        });
        rows
    };

    for who in [&f.admin, &f.teacher, &f.learner, &f.client] {
        let mut compact = f.browser_workspace(who, &f.run).await?;
        let compact_sorted = sort_roster(&compact["roster"]);
        compact["roster"] = Value::Array(compact_sorted);

        let mut expected = f.workspace(who, &f.run).await?;
        expected["attendance_history"] = json!([]);
        expected["questions"] = json!([]);
        let mut expected_roster = sort_roster(&expected["roster"]);
        for person in &mut expected_roster {
            person["sessions"] = json!([]);
        }
        expected["roster"] = Value::Array(expected_roster);
        assert_eq!(compact, expected);
    }

    let both = f
        .actor_json(
            &f.teacher,
            &format!(
                "select jsonb_build_object(\n              'compact', public.course_workspace({}, 'browser_compact'),\n              'legacy', public.course_workspace({}))",
                q(&f.run),
                q(&f.run),
            ),
        )
        .await?;
    assert_eq!(both["compact"]["attendance_history"], json!([]));
    assert_eq!(both["compact"]["questions"], json!([]));
    assert_eq!(
        both["legacy"]["questions"]
            .as_array()
            .expect("questions")
            .len(),
        56
    );
    assert_eq!(
        both["legacy"]["attendance_history"]
            .as_array()
            .expect("attendance_history")
            .len(),
        2
    );
    let legacy_learner = both["legacy"]["roster"]
        .as_array()
        .expect("roster")
        .iter()
        .find(|r| r["user_id"].as_str() == Some(f.learner.as_str()))
        .expect("learner row");
    assert_eq!(legacy_learner["sessions"][0]["version"], 2);

    let projection = f
        .actor_json(
            &f.admin,
            &format!(
                "select jsonb_build_object(\n              'browser', public.course_workspace({}, 'browser')->'share_options',\n              'compact', public.course_workspace({}, 'browser_compact')->'share_options',\n              'legacy', public.course_workspace({})->'share_options')",
                q(&f.run),
                q(&f.run),
                q(&f.run),
            ),
        )
        .await?;
    assert_eq!(projection["browser"], projection["legacy"]);
    assert_eq!(projection["compact"], json!([]));
    assert_eq!(
        f.sql("select (provolatile = 's' and proconfig = array['search_path=\"\"'])\n              from pg_proc where oid = 'public.course_workspace(uuid,text)'::regprocedure")
            .await?,
        "t"
    );
    assert_eq!(
        f.sql("select\n              to_regprocedure('private.course_workspace_before_premium(uuid)') is null\n              and to_regprocedure('private.course_workspace_before_personal_register(uuid)') is null\n              and to_regprocedure('private.standard_course_workspace(uuid,jsonb)') is null")
            .await?,
        "t"
    );
    let reg = f
        .rpc(
            &f.teacher,
            "course_session_register",
            &[q(&f.run), q(&f.session)],
        )
        .await?;
    let learner_reg = reg["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["user_id"].as_str() == Some(f.learner.as_str()))
        .expect("learner reg row");
    assert_eq!(learner_reg["status"], "present");
    assert_rejects(f.browser_workspace(&f.foreign, &f.run).await, "42501");
    assert_rejects(
        f.rpc(&f.admin, "course_workspace", &[q(&f.run), q("unknown")])
            .await,
        "22023",
    );
    assert_eq!(
        f.sql(
            "select has_function_privilege('anon','public.course_workspace(uuid,text)','execute')"
        )
        .await?,
        "f"
    );
    Ok(())
}

async fn check_feedback_anonymity(f: &Fixture) -> Result<(), QaError> {
    f.action(
        &f.learner,
        "feedback",
        json!({
            "rating": 5,
            "comment": "Useful practical work",
        }),
        0,
        &f.run,
    )
    .await?;
    assert_eq!(
        f.workspace(&f.teacher, &f.run).await?["feedback_summary"]["average"],
        Value::Null
    );
    f.action(
        &f.second,
        "feedback",
        json!({
            "rating": 4,
            "comment": "Helpful examples",
        }),
        0,
        &f.run,
    )
    .await?;
    f.action(
        &f.third,
        "feedback",
        json!({
            "rating": 3,
            "comment": "More time for practice",
        }),
        0,
        &f.run,
    )
    .await?;
    let summary = f.workspace(&f.teacher, &f.run).await?["feedback_summary"].clone();
    assert_eq!(summary["count"], 3);
    assert_eq!(json_as_f64(&summary["average"]), Some(4.0));
    assert!(!serde_json::to_string(&summary)?.contains(&f.learner));
    assert_rejects(
        f.action(
            &f.learner,
            "feedback",
            json!({"rating": 5, "comment": "Before completion"}),
            0,
            &f.current,
        )
        .await,
        "42501",
    );
    Ok(())
}

async fn check_mini_quiz(f: &Fixture) -> Result<(), QaError> {
    f.action(
        &f.teacher,
        "quiz_config",
        json!({
            "questions": [
                {"prompt": "Read a directory?", "options": ["ls", "rm"], "correct": 0},
            ],
            "pass_percent": 80,
            "max_attempts": 2,
            "published": true,
        }),
        0,
        &f.run,
    )
    .await?;
    assert!(
        !f.workspace(&f.learner, &f.run).await?["quiz"]["questions"][0]
            .as_object()
            .expect("question object")
            .contains_key("correct")
    );
    let request = random_uuid();
    assert_eq!(
        f.action(
            &f.learner,
            "quiz_attempt",
            json!({"answers": [1], "request_id": request}),
            1,
            &f.run,
        )
        .await?["passed"],
        false
    );
    assert_eq!(
        f.action(
            &f.learner,
            "quiz_attempt",
            json!({"answers": [1], "request_id": request}),
            1,
            &f.run,
        )
        .await?["passed"],
        false
    );
    assert_eq!(
        f.action(
            &f.learner,
            "quiz_attempt",
            json!({"answers": [0], "request_id": random_uuid()}),
            1,
            &f.run,
        )
        .await?["passed"],
        true
    );
    assert_rejects(
        f.action(
            &f.learner,
            "quiz_attempt",
            json!({"answers": [0], "request_id": random_uuid()}),
            1,
            &f.run,
        )
        .await,
        "22023",
    );
    Ok(())
}

async fn check_completion_and_xapi(f: &Fixture) -> Result<(), QaError> {
    let completion_status = |who: &str, target: Option<&str>, scope: &str| {
        let who = who.to_owned();
        let target_arg = target.map(q).unwrap_or_else(|| "null".to_owned());
        let scope = scope.to_owned();
        async move {
            f.rpc(&who, "course_completion_status", &[q(&scope), target_arg])
                .await
        }
    };

    let ready = completion_status(&f.learner, None, &f.run).await?;
    assert_eq!(
        ready,
        json!({
            "enrolment_completed": true,
            "session_count": 1,
            "ended_count": 1,
            "verified_count": 1,
            "ends_at": ready["ends_at"],
            "quiz_version": 1,
            "quiz_passed": true,
            "reverify_required": false,
            "rule_version": 1,
            "state": "ready",
        })
    );
    assert!(parse_ts_ms(ready["ends_at"].as_str().expect("ends_at"))? < now_ms());
    assert_eq!(
        completion_status(&f.teacher, Some(&f.learner), &f.run).await?,
        ready
    );
    let missing = completion_status(&f.second, None, &f.run).await?;
    assert_eq!(missing["state"], "pending");
    assert_eq!(missing["verified_count"], 0);
    assert_eq!(missing["quiz_passed"], false);
    assert_rejects(
        completion_status(&f.second, Some(&f.learner), &f.run).await,
        "42501",
    );
    assert_rejects(
        completion_status(&f.client, Some(&f.learner), &f.run).await,
        "42501",
    );
    assert_rejects(
        completion_status(&f.foreign, Some(&f.learner), &f.run).await,
        "42501",
    );
    assert_rejects(
        completion_status(&f.learner, None, &random_uuid()).await,
        "42501",
    );
    assert_rejects(
        f.action(&f.second, "completion_issue", json!({}), 0, &f.run)
            .await,
        "22023",
    );

    let completion = f
        .action(&f.learner, "completion_issue", json!({}), 0, &f.run)
        .await?["id"]
        .as_str()
        .expect("completion id")
        .to_owned();
    assert_eq!(
        f.action(&f.learner, "completion_issue", json!({}), 0, &f.run)
            .await?["id"],
        completion
    );
    assert_eq!(
        completion_status(&f.learner, None, &f.run).await?["state"],
        "issued"
    );

    let future = random_uuid();
    f.sql(&format!(
        "insert into public.course_sessions(id, course_run_id, starts_at, ends_at)\n              values ({}, {}, now() + interval '1 day', now() + interval '25 hours')",
        q(&future),
        q(&f.run),
    ))
    .await?;
    assert_eq!(
        completion_status(&f.learner, None, &f.run).await?["state"],
        "issued"
    );
    let future_missing = completion_status(&f.second, None, &f.run).await?;
    assert_eq!(future_missing["session_count"], 2);
    assert_eq!(future_missing["ended_count"], 1);
    assert!(parse_ts_ms(future_missing["ends_at"].as_str().expect("ends_at"))? > now_ms());
    f.sql(&format!(
        "delete from public.course_sessions where id={}",
        q(&future)
    ))
    .await?;

    let xapi = |who: &str, from: Option<&str>, until: Option<&str>| {
        let who = who.to_owned();
        let from_owned = from.map(str::to_owned);
        let until_owned = until.map(str::to_owned);
        async move {
            let now = now_ms();
            let from_str = match from_owned {
                Some(s) => s,
                None => format_utc_millis(now - 86_400_000)?,
            };
            let until_str = match until_owned {
                Some(s) => s,
                None => format_utc_millis(now + 86_400_000)?,
            };
            f.rpc(
                &who,
                "course_xapi_statements",
                &[q(&f.run), q(&from_str), q(&until_str)],
            )
            .await
        }
    };

    for who in [&f.learner, &f.teacher, &f.client, &f.foreign] {
        assert_rejects(xapi(who, None, None).await, "42501");
    }
    assert_rejects(
        xapi(
            &f.admin,
            Some("2020-01-01T00:00:00Z"),
            Some("2026-01-01T00:00:00Z"),
        )
        .await,
        "22023",
    );

    let monitor = |who: &str| {
        let who = who.to_owned();
        async move {
            f.actor_json(
                &who,
                &format!(
                    "select coalesce(public.course_xapi_delivery_monitor({}), 'null'::jsonb)",
                    q(&f.run)
                ),
            )
            .await
        }
    };
    let report = |who: &str, through: &str, failure: &str| {
        let who = who.to_owned();
        let through = through.to_owned();
        let failure = failure.to_owned();
        async move {
            f.rpc(
                &who,
                "report_course_xapi_delivery",
                &[
                    q(&f.run),
                    q(&through),
                    "2".to_owned(),
                    "1".to_owned(),
                    failure,
                ],
            )
            .await
        }
    };

    assert_eq!(monitor(&f.admin).await?, Value::Null);
    for who in [&f.learner, &f.teacher, &f.client, &f.foreign] {
        assert_rejects(monitor(who).await, "42501");
        assert_rejects(report(who, "2026-11-26T12:00:00Z", "null").await, "42501");
    }
    assert_eq!(
        report(&f.admin, "2026-11-26T12:00:00Z", &q("delivery")).await?,
        true
    );
    assert_eq!(monitor(&f.admin).await?["failure"], "delivery");
    assert_eq!(
        report(&f.admin, "2026-11-26T12:05:00Z", "null").await?,
        true
    );
    let delivered = monitor(&f.admin).await?;
    assert_eq!(delivered["failure"], Value::Null);
    assert_eq!(delivered["retries"], 1);
    assert_eq!(
        report(&f.admin, "2026-11-26T12:00:00Z", &q("delivery")).await?,
        true
    );
    assert_eq!(monitor(&f.admin).await?, delivered);

    let archive = xapi(&f.admin, None, None).await?;
    assert_xapi_archive(&archive)?;
    assert_eq!(xapi(&f.admin, None, None).await?, archive);
    let statements = archive["statements"].as_array().expect("statements");
    let completed_statement = statements
        .iter()
        .find(|entry| {
            entry["verb"]["id"]
                .as_str()
                .is_some_and(|s| s.ends_with("/completed"))
        })
        .expect("completed statement");
    let attempted_statement = statements
        .iter()
        .find(|entry| {
            entry["verb"]["id"]
                .as_str()
                .is_some_and(|s| s.ends_with("/attempted"))
        })
        .expect("attempted statement");
    assert_eq!(completed_statement["actor"], attempted_statement["actor"]);
    assert_ne!(completed_statement["actor"]["account"]["name"], f.learner);
    let archive_str = serde_json::to_string(&archive)?;
    assert!(!archive_str.contains(&f.learner));
    assert!(!archive_str.contains("Fictional practical Linux"));

    let document = f
        .rpc(
            &f.learner,
            "course_document_access",
            &[q("completion"), q(&completion)],
        )
        .await?;
    assert_eq!(document["course"], "Fictional practical Linux");
    assert_eq!(document["verified_minutes"], 60);
    assert_eq!(document["quiz_passed"], true);
    assert_rejects(
        f.rpc(
            &f.second,
            "course_document_access",
            &[q("completion"), q(&completion)],
        )
        .await,
        "42501",
    );
    assert_rejects(
        f.action(
            &f.teacher,
            "attendance_verify",
            json!({
                "session_id": f.session,
                "user_id": f.learner,
                "state": "absent",
                "minutes": 0,
                "reason": "Correction after issue",
            }),
            2,
            &f.run,
        )
        .await,
        "22023",
    );
    f.action(
        &f.teacher,
        "completion_revoke",
        json!({
            "id": completion,
            "reason": "Attendance evidence requires correction",
        }),
        0,
        &f.run,
    )
    .await?;

    let revoked_archive = xapi(&f.admin, None, None).await?;
    assert_xapi_archive(&revoked_archive)?;
    let revoked = revoked_archive["statements"]
        .as_array()
        .expect("statements")
        .iter()
        .find(|entry| {
            entry["verb"]["id"]
                .as_str()
                .is_some_and(|s| s.ends_with("/voided"))
        })
        .expect("voided statement");
    assert_eq!(revoked["object"]["id"], completed_statement["id"]);
    assert_ne!(revoked["actor"], completed_statement["actor"]);
    assert_eq!(
        completion_status(&f.learner, None, &f.run).await?["reverify_required"],
        true
    );
    assert_eq!(
        completion_status(&f.learner, None, &f.run).await?["state"],
        "pending"
    );
    assert_rejects(
        f.action(&f.learner, "completion_issue", json!({}), 0, &f.run)
            .await,
        "22023",
    );
    assert_rejects(
        f.rpc(
            &f.learner,
            "course_document_access",
            &[q("completion"), q(&completion)],
        )
        .await,
        "42501",
    );
    f.action(
        &f.teacher,
        "attendance_verify",
        json!({
            "session_id": f.session,
            "user_id": f.learner,
            "state": "absent",
            "minutes": 0,
            "reason": "Corrected attendance evidence",
        }),
        2,
        &f.run,
    )
    .await?;
    let reverified_absent = completion_status(&f.learner, None, &f.run).await?;
    assert_eq!(reverified_absent["reverify_required"], false);
    assert_eq!(reverified_absent["verified_count"], 0);
    assert_eq!(reverified_absent["state"], "pending");
    assert_rejects(
        f.action(&f.learner, "completion_issue", json!({}), 0, &f.run)
            .await,
        "22023",
    );
    f.action(
        &f.teacher,
        "attendance_verify",
        json!({
            "session_id": f.session,
            "user_id": f.learner,
            "state": "attended",
            "minutes": 60,
            "reason": "New documented verification after correction",
        }),
        3,
        &f.run,
    )
    .await?;
    assert_eq!(completion_status(&f.learner, None, &f.run).await?, ready);
    let replacement = f
        .action(&f.learner, "completion_issue", json!({}), 0, &f.run)
        .await?["id"]
        .as_str()
        .expect("replacement id")
        .to_owned();
    assert_ne!(replacement, completion);
    Ok(())
}

async fn check_gradebook(f: &Fixture) -> Result<(), QaError> {
    let peer_attempt = f
        .action(
            &f.second,
            "quiz_attempt",
            json!({"answers": [1], "request_id": random_uuid()}),
            1,
            &f.run,
        )
        .await?;
    let initial = f.gradebook(&f.teacher, &f.run, 0, 20).await?;
    let learner_row = |page: &Value| -> Value {
        page["learners"]
            .as_array()
            .expect("learners")
            .iter()
            .find(|row| row["user_id"].as_str() == Some(f.learner.as_str()))
            .cloned()
            .expect("learner row")
    };
    let read_learner_row = || async {
        Ok::<Value, QaError>(learner_row(&f.gradebook(&f.teacher, &f.run, 0, 20).await?))
    };
    let own = || f.gradebook(&f.learner, &f.run, 0, 20);

    let best = learner_row(&initial)["best_attempt"].clone();
    let peer_row = initial["learners"]
        .as_array()
        .expect("learners")
        .iter()
        .find(|row| row["user_id"].as_str() == Some(f.second.as_str()))
        .expect("peer row");
    assert_eq!(initial["can_manage"], true);
    assert_eq!(initial["policy"], Value::Null);
    assert_eq!(initial["own_grade"], Value::Null);
    assert_eq!(best["quiz_version"], 1);
    assert_eq!(best["score"], 100);
    assert_eq!(best["passed"], true);
    assert_eq!(peer_row["best_attempt"]["id"], peer_attempt["id"]);
    assert_eq!(peer_row["best_attempt"]["score"], 0);
    assert_eq!(learner_row(&initial)["preview"], Value::Null);
    assert_eq!(learner_row(&initial)["grade"], Value::Null);

    let page = f.gradebook(&f.teacher, &f.run, 1, 1).await?;
    assert_eq!(page["total"], 3);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["limit"], 1);
    assert_eq!(
        page["learners"].as_array().expect("learners").as_slice(),
        &initial["learners"].as_array().expect("learners")[1..2]
    );

    let band_policy = json!({
        "scheme": "bands",
        "bands": [{"minimum": 80, "label": "Pass"}, {"minimum": 0, "label": "Review"}],
    });
    let percent_policy = json!({"scheme": "percentage", "bands": []});
    let publish = json!({
        "user_id": f.learner,
        "attempt_id": best["id"],
        "expected_revision": 0,
        "reason": "",
    });
    for who in [&f.foreign, &f.client] {
        assert_rejects(f.gradebook(who, &f.run, 0, 20).await, "42501");
    }
    assert_rejects(f.gradebook(&f.teacher, &f.current, 0, 20).await, "42501");
    assert_rejects(
        f.action(
            &f.teacher,
            "gradebook_policy",
            band_policy.clone(),
            0,
            &f.current,
        )
        .await,
        "42501",
    );
    for who in [&f.foreign, &f.client, &f.learner] {
        assert_rejects(
            f.action(who, "gradebook_policy", band_policy.clone(), 0, &f.run)
                .await,
            "42501",
        );
    }
    assert_eq!(
        f.action(
            &f.teacher,
            "gradebook_policy",
            band_policy.clone(),
            0,
            &f.run
        )
        .await?["version"],
        1
    );
    let band_page = f.gradebook(&f.teacher, &f.run, 0, 20).await?;
    assert_eq!(
        json!({
            "version": band_page["policy"]["version"],
            "scheme": band_page["policy"]["scheme"],
            "bands": band_page["policy"]["bands"],
        }),
        json!({
            "version": 1,
            "scheme": band_policy["scheme"],
            "bands": band_policy["bands"],
        })
    );
    assert_eq!(
        learner_row(&band_page)["preview"],
        json!({"grade_percent": null, "grade_label": "Pass"})
    );
    assert_eq!(
        own().await?,
        json!({
            "can_manage": false, "policy": null, "learners": [], "own_grade": null, "total": 0, "offset": 0, "limit": 20,
        })
    );

    assert_rejects(
        f.action(&f.learner, "gradebook_publish", publish.clone(), 1, &f.run)
            .await,
        "42501",
    );
    let mut foreign_publish = publish.clone();
    foreign_publish["user_id"] = json!(f.foreign);
    assert_rejects(
        f.action(&f.teacher, "gradebook_publish", foreign_publish, 1, &f.run)
            .await,
        "42501",
    );
    let mut wrong_attempt_publish = publish.clone();
    wrong_attempt_publish["attempt_id"] = peer_attempt["id"].clone();
    assert_rejects(
        f.action(
            &f.teacher,
            "gradebook_publish",
            wrong_attempt_publish,
            1,
            &f.run,
        )
        .await,
        "PT409",
    );
    assert_rejects(
        f.action(&f.teacher, "gradebook_publish", publish.clone(), 0, &f.run)
            .await,
        "PT409",
    );
    assert_eq!(
        f.action(&f.teacher, "gradebook_publish", publish.clone(), 1, &f.run,)
            .await?["revision"],
        1
    );
    let mut published_grade = read_learner_row().await?["grade"].clone();
    let initial_reason = published_grade
        .as_object_mut()
        .expect("grade object")
        .remove("reason")
        .unwrap_or(Value::Null);
    assert_eq!(initial_reason, Value::Null);
    parse_ts_ms(
        published_grade["published_at"]
            .as_str()
            .expect("published_at"),
    )?;
    assert_eq!(
        published_grade,
        json!({
            "attempt_id": best["id"],
            "quiz_version": 1,
            "score": 100,
            "passed": true,
            "revision": 1,
            "policy_version": 1,
            "grade_percent": null,
            "grade_label": "Pass",
            "corrected": false,
            "published_at": published_grade["published_at"],
        })
    );
    assert_eq!(own().await?["own_grade"], published_grade);
    assert_eq!(
        f.gradebook(&f.second, &f.run, 0, 20).await?,
        json!({
            "can_manage": false, "policy": null, "learners": [], "own_grade": null, "total": 0, "offset": 0, "limit": 20,
        })
    );

    assert_rejects(
        f.action(
            &f.admin,
            "gradebook_policy",
            percent_policy.clone(),
            0,
            &f.run,
        )
        .await,
        "PT409",
    );
    assert_eq!(
        f.action(&f.admin, "gradebook_policy", percent_policy, 1, &f.run)
            .await?["version"],
        2
    );
    assert_eq!(
        read_learner_row().await?["preview"],
        json!({"grade_percent": 100, "grade_label": null})
    );
    assert_eq!(own().await?["own_grade"], published_grade);

    let correct = json!({
        "user_id": f.learner,
        "grade_value": "85",
        "expected_revision": 1,
        "reason": "Reviewed fictional assessment",
    });
    assert_rejects(
        f.action(&f.learner, "gradebook_correct", correct.clone(), 2, &f.run)
            .await,
        "42501",
    );
    assert_rejects(
        f.action(&f.teacher, "gradebook_correct", correct.clone(), 1, &f.run)
            .await,
        "PT409",
    );
    let mut bad_rev = correct.clone();
    bad_rev["expected_revision"] = json!(0);
    assert_rejects(
        f.action(&f.teacher, "gradebook_correct", bad_rev, 2, &f.run)
            .await,
        "PT409",
    );
    let mut empty_reason = correct.clone();
    empty_reason["reason"] = json!("");
    assert_rejects(
        f.action(&f.teacher, "gradebook_correct", empty_reason, 2, &f.run)
            .await,
        "22023",
    );
    assert_eq!(
        f.action(&f.teacher, "gradebook_correct", correct.clone(), 2, &f.run,)
            .await?["revision"],
        2
    );
    assert_rejects(
        f.action(&f.teacher, "gradebook_correct", correct.clone(), 2, &f.run)
            .await,
        "PT409",
    );
    let mut corrected_grade = read_learner_row().await?["grade"].clone();
    let reason = corrected_grade
        .as_object_mut()
        .expect("grade object")
        .remove("reason")
        .unwrap_or(Value::Null);
    assert_eq!(reason, correct["reason"]);
    parse_ts_ms(
        corrected_grade["published_at"]
            .as_str()
            .expect("published_at"),
    )?;
    assert_eq!(
        corrected_grade,
        json!({
            "attempt_id": best["id"],
            "quiz_version": 1,
            "score": 100,
            "passed": true,
            "revision": 2,
            "policy_version": 2,
            "grade_percent": 85,
            "grade_label": null,
            "corrected": true,
            "published_at": corrected_grade["published_at"],
        })
    );
    let learner_page = own().await?;
    assert_eq!(
        learner_page,
        json!({
            "can_manage": false, "policy": null, "learners": [], "own_grade": corrected_grade, "total": 0, "offset": 0, "limit": 20,
        })
    );

    f.action(
        &f.teacher,
        "quiz_config",
        json!({
            "questions": [{"prompt": "Read a parent directory?", "options": ["ls ..", "pwd"], "correct": 0}],
            "pass_percent": 80, "max_attempts": 2, "published": true,
        }),
        1,
        &f.run,
    )
    .await?;
    assert_eq!(read_learner_row().await?["best_attempt"], Value::Null);
    let new_attempt = f
        .action(
            &f.learner,
            "quiz_attempt",
            json!({"answers": [1], "request_id": random_uuid()}),
            2,
            &f.run,
        )
        .await?;
    let replacement_row = read_learner_row().await?;
    assert_eq!(replacement_row["best_attempt"]["id"], new_attempt["id"]);
    assert_eq!(replacement_row["best_attempt"]["quiz_version"], 2);
    assert_eq!(
        replacement_row["preview"],
        json!({"grade_percent": 0, "grade_label": null})
    );
    let mut stale_publish = publish.clone();
    stale_publish["expected_revision"] = json!(2);
    stale_publish["reason"] = reason.clone();
    assert_rejects(
        f.action(&f.teacher, "gradebook_publish", stale_publish, 2, &f.run)
            .await,
        "PT409",
    );
    let mut corrected = corrected_grade.clone();
    corrected
        .as_object_mut()
        .expect("object")
        .insert("reason".to_owned(), reason.clone());
    assert_eq!(replacement_row["grade"], corrected);
    assert_eq!(own().await?, learner_page);

    let read_history = |who: &str,
                        user: Option<&str>,
                        before: Option<i64>,
                        limit: i64,
                        course: &str| {
        let who = who.to_owned();
        let user_arg = user.map(q).unwrap_or_else(|| "null".to_owned());
        let before_arg = before.map_or_else(|| "null".to_owned(), |b| b.to_string());
        let course = course.to_owned();
        async move {
            f.actor_json(
                &who,
                &format!(
                    "select public.course_gradebook_history({},\n              {user_arg}, {before_arg}, {limit})",
                    q(&course)
                ),
            )
            .await
        }
    };
    let export_grades = |who: &str, course: &str| {
        let who = who.to_owned();
        let course = course.to_owned();
        async move {
            f.actor_json(
                &who,
                &format!("select public.course_gradebook_export({})", q(&course)),
            )
            .await
        }
    };

    let mut original = published_grade.clone();
    original
        .as_object_mut()
        .expect("object")
        .insert("reason".to_owned(), Value::Null);
    assert_eq!(
        read_history(&f.teacher, Some(&f.learner), None, 1, &f.run).await?,
        json!({"revisions": [corrected], "next_before": 2})
    );
    assert_eq!(
        read_history(&f.teacher, Some(&f.learner), Some(2), 1, &f.run).await?,
        json!({"revisions": [original], "next_before": null})
    );
    assert_eq!(
        read_history(&f.learner, None, None, 20, &f.run).await?,
        json!({"revisions": [corrected_grade, published_grade], "next_before": null})
    );
    assert_rejects(
        read_history(&f.second, Some(&f.learner), None, 20, &f.run).await,
        "42501",
    );
    assert_rejects(
        read_history(&f.client, Some(&f.learner), None, 20, &f.run).await,
        "42501",
    );
    assert_rejects(
        read_history(&f.teacher, Some(&f.learner), None, 0, &f.run).await,
        "22023",
    );
    assert_rejects(
        read_history(&f.teacher, Some(&f.learner), None, 20, &f.current).await,
        "42501",
    );
    assert_rejects(export_grades(&f.learner, &f.run).await, "42501");
    assert_rejects(export_grades(&f.client, &f.run).await, "42501");
    let exported: Vec<Value> = export_grades(&f.teacher, &f.run)
        .await?
        .as_array()
        .expect("export array")
        .iter()
        .map(|row| json!({"user_id": row["user_id"], "grade": row["grade"]}))
        .collect();
    assert_eq!(
        exported,
        vec![json!({"user_id": f.learner, "grade": corrected_grade})]
    );

    let mut replace = publish.clone();
    replace["attempt_id"] = new_attempt["id"].clone();
    replace["expected_revision"] = json!(2);
    replace["reason"] = json!("New quiz attempt reviewed");
    let (rel_a, rel_b) = tokio::join!(
        f.action(&f.teacher, "gradebook_publish", replace.clone(), 2, &f.run),
        f.action(&f.admin, "gradebook_publish", replace.clone(), 2, &f.run),
    );
    let (ok_val, err_val) = match (rel_a, rel_b) {
        (Ok(v), Err(e)) | (Err(e), Ok(v)) => (v, e),
        (Ok(_), Ok(_)) => return Err(QaError::new("expected one concurrent release to fail")),
        (Err(e1), Err(e2)) => return Err(QaError::new(format!("both failed: {e1}; {e2}"))),
    };
    assert_eq!(ok_val, json!({"revision": 3}));
    assert!(err_val.matches("PT409"), "expected PT409, got {err_val}");

    let replacement_grade = own().await?["own_grade"].clone();
    assert_eq!(replacement_grade["attempt_id"], new_attempt["id"]);
    assert_eq!(replacement_grade["quiz_version"], 2);
    assert_eq!(replacement_grade["grade_percent"], 0);
    assert_eq!(replacement_grade["passed"], false);
    let mut replacement_with_reason = replacement_grade.clone();
    replacement_with_reason
        .as_object_mut()
        .expect("object")
        .insert("reason".to_owned(), replace["reason"].clone());
    assert_eq!(
        read_history(&f.teacher, Some(&f.learner), None, 20, &f.run).await?,
        json!({
            "revisions": [replacement_with_reason, corrected, original],
            "next_before": null,
        })
    );
    let exported_after: Vec<Value> = export_grades(&f.teacher, &f.run)
        .await?
        .as_array()
        .expect("export array")
        .iter()
        .map(|row| row["grade"].clone())
        .collect();
    assert_eq!(exported_after, vec![replacement_grade]);

    f.sql(&format!(
        "update private.company_participant_memberships set status='removed', removed_at=now()\n            where organisation_id={} and user_id={}",
        q(&f.org),
        q(&f.learner),
    ))
    .await?;
    let body_res: Result<(), QaError> = async {
        let current_gb = f.gradebook(&f.teacher, &f.run, 0, 20).await?;
        assert_eq!(
            current_gb["total"].as_i64().expect("total"),
            band_page["total"].as_i64().expect("total") - 1
        );
        assert!(
            !current_gb["learners"]
                .as_array()
                .expect("learners")
                .iter()
                .any(|row| row["user_id"].as_str() == Some(f.learner.as_str()))
        );
        assert_eq!(export_grades(&f.teacher, &f.run).await?, json!([]));
        assert_rejects(
            read_history(&f.teacher, Some(&f.learner), None, 20, &f.run).await,
            "42501",
        );
        assert_eq!(
            read_history(&f.admin, Some(&f.learner), None, 20, &f.run).await?,
            json!({
                "revisions": [replacement_with_reason, corrected, original],
                "next_before": null,
            })
        );
        Ok(())
    }
    .await;

    let cleanup_res = f
        .sql(&format!(
            "update private.company_participant_memberships set status='active', removed_at=null\n                where organisation_id={} and user_id={}",
            q(&f.org),
            q(&f.learner),
        ))
        .await;
    body_res?;
    cleanup_res?;
    Ok(())
}

async fn check_repeat_client_request(f: &Fixture) -> Result<(), QaError> {
    let original = random_uuid();
    let key = random_uuid();
    let payload = json!({
        "title": "Delivered fictional request",
        "description": "Original scope",
        "delivery_type": "online",
        "location": "https://example.invalid/class",
        "time_zone": "Europe/Berlin",
        "sessions": [],
        "topic_ids": [],
        "gross_amount": 100,
        "gross_total_amount": 100,
        "currency": "EUR",
        "rate_unit": "fixed_total",
    });
    let payload_str = serde_json::to_string(&payload)?;
    f.sql(&format!(
        "insert into public.job_sessions(job_id, starts_at, ends_at)\n                 values ({}, now() - interval '2 days 1 hour', now() - interval '2 days');\n                insert into private.client_course_requests(id, organisation_id, requested_by, client_id, payload, status, job_id)\n                values ({}, {}, {}, {}, {}, 'published', {});",
        q(&f.job),
        q(&original),
        q(&f.org),
        q(&f.client),
        q(&random_uuid()),
        q(&payload_str),
        q(&f.job),
    ))
    .await?;

    let now = now_ms();
    let sessions = json!([
        {
            "starts_at": format_utc_millis(now + 7 * 86_400_000)?,
            "ends_at": format_utc_millis(now + 7 * 86_400_000 + 3_600_000)?,
        }
    ]);
    let portal = ContractValidator::portal();
    portal.validate_rpc_request(
        "repeat_client_request",
        &json!({
            "p_request_id": original,
            "p_sessions": sessions,
            "p_client_id": key,
        }),
    )?;
    let sessions_str = serde_json::to_string(&sessions)?;
    let created = f
        .rpc(
            &f.client,
            "repeat_client_request",
            &[q(&original), q(&sessions_str), q(&key)],
        )
        .await?;
    portal.validate_rpc_response("repeat_client_request", 200, &created)?;
    assert_eq!(
        f.rpc(
            &f.client,
            "repeat_client_request",
            &[q(&original), q(&sessions_str), q(&key)],
        )
        .await?,
        created
    );
    let created_id = created.as_str().expect("created uuid");
    let record = f
        .sql_json(&format!(
            "select jsonb_build_object('status',status,'job_id',job_id,'payload',payload)from private.client_course_requests where id={}",
            q(created_id)
        ))
        .await?;
    assert_eq!(record["status"], "submitted");
    assert_eq!(record["job_id"], Value::Null);
    assert_eq!(record["payload"]["gross_total_amount"], 100);
    assert_eq!(record["payload"]["title"], payload["title"]);
    assert_rejects(
        f.rpc(
            &f.foreign,
            "repeat_client_request",
            &[q(&original), q(&sessions_str), q(&random_uuid())],
        )
        .await,
        "42501",
    );
    Ok(())
}

async fn check_portfolio_entries(f: &Fixture) -> Result<(), QaError> {
    let id = random_uuid();
    let read = |who: &str, course: Option<&str>, entry: Option<&str>, full: bool| {
        let who = who.to_owned();
        let args = vec![
            course.map(q).unwrap_or_else(|| "null".to_owned()),
            entry.map(q).unwrap_or_else(|| "null".to_owned()),
            full.to_string(),
        ];
        async move { f.rpc(&who, "learning_portfolio", &args).await }
    };
    let edit = |who: &str, name: &str, payload: Value, version: i64| {
        let who = who.to_owned();
        let name = name.to_owned();
        let id = id.clone();
        async move {
            let payload_str = serde_json::to_string(&payload)?;
            f.rpc(
                &who,
                "learning_portfolio_command",
                &[q(&id), q(&name), q(&payload_str), version.to_string()],
            )
            .await
        }
    };

    let first = json!({
        "title": "Fictional learning reflection",
        "body": "Revision one notes",
        "reflection": {"goal": "Read a routing table", "outcome": "Find the default route"},
    });
    let mut bad_reflection = first.clone();
    bad_reflection["reflection"] = json!({"goal": ["invalid"]});
    assert_rejects(edit(&f.learner, "save", bad_reflection, 0).await, "22023");
    assert_eq!(
        edit(&f.learner, "save", first.clone(), 0).await?["revision"],
        1
    );
    assert_eq!(
        edit(&f.learner, "save", first.clone(), 0).await?["revision"],
        1
    );
    let learner_portfolio = read(&f.learner, None, None, false).await?;
    assert_eq!(learner_portfolio["entries"][0]["history"], Value::Null);
    assert!(
        learner_portfolio["targets"]
            .as_array()
            .expect("targets")
            .iter()
            .any(|t| {
                t["course_id"].as_str() == Some(f.run.as_str())
                    && t["teacher_id"].as_str() == Some(f.teacher.as_str())
            })
    );
    for who in [&f.admin, &f.teacher, &f.second, &f.client] {
        assert_eq!(read(who, None, None, false).await?["entries"], json!([]));
        assert_rejects(read(who, None, Some(&id), false).await, "42501");
        assert_rejects(edit(who, "save", first.clone(), 1).await, "42501");
    }
    assert_eq!(
        read(&f.teacher, Some(&f.run), None, false).await?["shares"],
        json!([])
    );
    assert_rejects(read(&f.admin, Some(&f.run), None, false).await, "42501");
    assert_rejects(
        edit(
            &f.learner,
            "share",
            json!({"course_id": f.run, "teacher_id": f.admin}),
            1,
        )
        .await,
        "42501",
    );
    let recipient = json!({"course_id": f.run, "teacher_id": f.teacher});
    let receipt = edit(&f.learner, "share", recipient.clone(), 1).await?["share_id"]
        .as_str()
        .expect("share_id")
        .to_owned();
    assert_eq!(
        edit(&f.learner, "share", recipient.clone(), 1).await?["share_id"],
        receipt
    );
    let second_revision = json!({
        "title": "New private title",
        "body": "Revision two remains private",
        "reflection": {"next_step": "Check the next network"},
    });
    assert_eq!(
        edit(&f.learner, "save", second_revision.clone(), 1).await?["revision"],
        2
    );
    assert_rejects(edit(&f.learner, "save", first.clone(), 1).await, "PT409");
    assert_rejects(
        edit(&f.learner, "share", recipient.clone(), 1).await,
        "PT409",
    );

    let shared = read(&f.teacher, Some(&f.run), None, false).await?["shares"].clone();
    assert_eq!(shared.as_array().expect("shares").len(), 1);
    assert_eq!(shared[0]["id"], receipt);
    assert_eq!(shared[0]["revision"], 1);
    assert_eq!(shared[0]["body"], first["body"]);
    assert_eq!(shared[0]["title"], first["title"]);
    assert_eq!(shared[0]["reflection"], first["reflection"]);

    let export_entry = read(&f.learner, None, None, true).await?["entries"][0].clone();
    let hist = export_entry["history"].as_array().expect("history");
    assert_eq!(
        hist.iter().map(|h| h["body"].clone()).collect::<Vec<_>>(),
        vec![second_revision["body"].clone(), first["body"].clone()]
    );
    assert_eq!(
        hist.iter()
            .map(|h| h["reflection"].clone())
            .collect::<Vec<_>>(),
        vec![
            second_revision["reflection"].clone(),
            first["reflection"].clone()
        ]
    );

    assert_rejects(
        edit(&f.admin, "revoke", json!({"share_id": receipt}), 0).await,
        "42501",
    );
    edit(&f.learner, "revoke", json!({"share_id": receipt}), 0).await?;
    assert_eq!(
        read(&f.teacher, Some(&f.run), None, false).await?["shares"],
        json!([])
    );
    assert!(
        read(&f.learner, None, Some(&id), false).await?["entries"][0]["shares"][0]["revoked_at"]
            .is_string()
    );
    edit(&f.learner, "share", recipient.clone(), 2).await?;
    assert_eq!(
        read(&f.teacher, Some(&f.run), None, false).await?["shares"][0]["revision"],
        2
    );
    assert_rejects(
        edit(&f.admin, "archive", json!({"state_revision": 0}), 2).await,
        "42501",
    );
    assert_rejects(
        edit(&f.learner, "archive", json!({"state_revision": 0}), 1).await,
        "PT409",
    );
    assert_rejects(
        edit(
            &f.learner,
            "delete",
            json!({"state_revision": 0, "title": second_revision["title"]}),
            2,
        )
        .await,
        "22023",
    );
    let (arch_a, arch_b) = tokio::join!(
        edit(&f.learner, "archive", json!({"state_revision": 0}), 2),
        edit(&f.learner, "archive", json!({"state_revision": 0}), 2),
    );
    arch_a?;
    arch_b?;

    let archived = read(&f.learner, None, Some(&id), false).await?["entries"][0].clone();
    assert_eq!(archived["state_revision"], 1);
    assert!(archived["archived_at"].is_string());
    assert!(
        archived["shares"]
            .as_array()
            .expect("shares")
            .iter()
            .all(|share| !share["revoked_at"].is_null())
    );
    assert_eq!(
        read(&f.teacher, Some(&f.run), None, false).await?["shares"],
        json!([])
    );
    assert_rejects(edit(&f.learner, "share", recipient, 2).await, "PT409");
    assert_rejects(edit(&f.learner, "save", first.clone(), 2).await, "PT409");
    assert_rejects(
        edit(&f.learner, "restore", json!({"state_revision": 0}), 2).await,
        "PT409",
    );
    edit(&f.learner, "restore", json!({"state_revision": 1}), 2).await?;
    assert_eq!(
        read(&f.learner, None, Some(&id), false).await?["entries"][0]["archived_at"],
        Value::Null
    );
    assert_eq!(
        read(&f.teacher, Some(&f.run), None, false).await?["shares"],
        json!([])
    );
    edit(&f.learner, "archive", json!({"state_revision": 2}), 2).await?;
    assert_rejects(
        edit(
            &f.learner,
            "delete",
            json!({"state_revision": 3, "title": "Wrong title"}),
            2,
        )
        .await,
        "22023",
    );
    let erase = json!({"state_revision": 3, "title": second_revision["title"]});
    assert_eq!(
        edit(&f.learner, "delete", erase.clone(), 2).await?,
        json!({"deleted": true})
    );
    assert_eq!(
        edit(&f.learner, "delete", erase, 2).await?,
        json!({"deleted": true})
    );
    assert_eq!(
        read(&f.learner, None, None, true).await?["entries"],
        json!([])
    );
    assert_rejects(read(&f.learner, None, Some(&id), false).await, "42501");
    assert_rejects(edit(&f.learner, "save", first, 0).await, "42501");
    assert_eq!(
        f.sql(&format!(
            "select count(*) from private.learning_portfolio_revisions where entry_id={};",
            q(&id)
        ))
        .await?,
        "0"
    );
    assert_eq!(
        f.sql(&format!(
            "select count(*) from private.learning_portfolio_shares where entry_id={};",
            q(&id)
        ))
        .await?,
        "0"
    );
    Ok(())
}

async fn check_portfolio_evidence(f: &Fixture) -> Result<(), QaError> {
    let id = random_uuid();
    let client_id = random_uuid();
    let hash = "b".repeat(64);
    let filename = "reflection.txt";

    let edit = |who: &str, action: &str, payload: Value, revision: i64| {
        let who = who.to_owned();
        let action = action.to_owned();
        let id = id.clone();
        async move {
            let payload_str = serde_json::to_string(&payload)?;
            f.rpc(
                &who,
                "learning_portfolio_command",
                &[q(&id), q(&action), q(&payload_str), revision.to_string()],
            )
            .await
        }
    };
    let reserve = |who: &str, checksum: &str| {
        let who = who.to_owned();
        let checksum = checksum.to_owned();
        let client_id = client_id.clone();
        async move {
            f.rpc(
                &who,
                "reserve_learning_portfolio_evidence",
                &[
                    q(filename),
                    q("text/plain"),
                    "26".to_owned(),
                    q(&client_id),
                    q(&checksum),
                ],
            )
            .await
        }
    };
    let read_file = |who: &str, target: &str, revision: i64, shared: bool, version: &str| {
        let who = who.to_owned();
        let target = target.to_owned();
        let version = version.to_owned();
        async move {
            f.rpc(
                &who,
                "learning_portfolio_evidence_access",
                &[
                    q(&target),
                    revision.to_string(),
                    shared.to_string(),
                    q(&version),
                ],
            )
            .await
        }
    };
    let view = |who: &str, course: Option<&str>| {
        let who = who.to_owned();
        let course_arg = course.map(q).unwrap_or_else(|| "null".to_owned());
        async move { f.rpc(&who, "learning_portfolio", &[course_arg]).await }
    };

    let file = reserve(&f.learner, &hash).await?;
    let other = reserve(&f.second, &hash).await?;
    assert_eq!(reserve(&f.learner, &hash).await?, file);
    assert_rejects(reserve(&f.learner, &"a".repeat(64)).await, "PT409");

    let file_doc_id = file["document_id"].as_str().expect("document_id");
    let file_ver_id = file["version_id"].as_str().expect("version_id");
    let other_ver_id = other["version_id"].as_str().expect("other version_id");
    assert_eq!(
        f.actor(
            &f.learner,
            &format!(
                "select count(*) from public.documents where id={}",
                q(file_doc_id)
            )
        )
        .await?,
        "0"
    );
    assert_eq!(
        f.actor(
            &f.learner,
            &format!(
                "select count(*) from public.document_versions where id={}",
                q(file_ver_id)
            )
        )
        .await?,
        "0"
    );
    assert_eq!(
        f.actor(
            &f.second,
            &format!(
                "select public.learning_portfolio_evidence_upload_status({},{}) is null",
                q(file_doc_id),
                q(file_ver_id),
            )
        )
        .await?,
        "t"
    );
    assert_rejects(
        f.rpc(
            &f.admin,
            "reserve_document",
            &[
                q(filename),
                q("text/plain"),
                "26".to_owned(),
                q("personal"),
                q("portfolio_evidence"),
                "null".to_owned(),
                "null".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await,
        "42501",
    );

    let text = json!({"title": "Evidence entry", "body": "Own notes"});
    edit(&f.learner, "save", text.clone(), 0).await?;
    assert_rejects(
        edit(&f.learner, "link", json!({"version_id": file_ver_id}), 1).await,
        "42501",
    );
    let lease = f
        .sql(&format!(
            "begin; set local role service_role; select public.deletion_upload_begin({},{}); commit",
            q(file_doc_id),
            q(file_ver_id),
        ))
        .await?;
    f.sql(&format!(
        "update public.documents set status='scanning' where id={};\n            update public.document_versions set status='scanning' where id={};",
        q(file_doc_id),
        q(file_ver_id),
    ))
    .await?;
    let verdict = |checksum: &str| {
        let sql_text = format!(
            "begin; set local role service_role;\n            select public.complete_document_upload({},{},{},{},'Luminovia file format validation v1');\n            commit",
            q(file_doc_id),
            q(file_ver_id),
            q(&lease),
            q(checksum),
        );
        async move { f.sql(&sql_text).await }
    };
    assert_rejects(verdict(&"a".repeat(64)).await, "22023");
    verdict(&hash).await?;
    f.sql(&format!(
        "begin; set local role service_role; select public.deletion_upload_end({}); commit",
        q(&lease)
    ))
    .await?;

    let version = json!({"version_id": file_ver_id});
    assert_eq!(
        edit(&f.learner, "link", version.clone(), 1).await?,
        json!({"revision": 2})
    );
    assert_eq!(
        edit(&f.learner, "link", version.clone(), 1).await?,
        json!({"revision": 2})
    );
    assert_rejects(edit(&f.second, "link", version.clone(), 2).await, "42501");
    assert_rejects(
        edit(&f.learner, "link", json!({"version_id": other_ver_id}), 2).await,
        "42501",
    );
    assert_eq!(
        read_file(&f.learner, &id, 2, false, file_ver_id).await?["name"],
        filename
    );
    assert_rejects(
        read_file(&f.teacher, &id, 2, false, file_ver_id).await,
        "42501",
    );
    assert_rejects(
        read_file(&f.learner, &id, 1, false, file_ver_id).await,
        "42501",
    );

    let recipient = json!({"course_id": f.run, "teacher_id": f.teacher});
    let share = edit(&f.learner, "share", recipient.clone(), 2).await?["share_id"]
        .as_str()
        .expect("share_id")
        .to_owned();
    let expected = json!({"name": filename, "version_id": file_ver_id});
    let teacher_view = view(&f.teacher, Some(&f.run)).await?;
    let share_item = teacher_view["shares"]
        .as_array()
        .expect("shares")
        .iter()
        .find(|item| item["id"].as_str() == Some(share.as_str()))
        .expect("share item");
    assert_eq!(share_item["evidence"], json!([expected]));
    assert_eq!(
        read_file(&f.teacher, &share, 2, true, file_ver_id).await?["sha256"],
        hash
    );
    for who in [&f.admin, &f.client, &f.second] {
        assert_rejects(read_file(who, &share, 2, true, file_ver_id).await, "42501");
    }
    assert_rejects(
        read_file(&f.teacher, &share, 1, true, file_ver_id).await,
        "42501",
    );
    assert_rejects(
        read_file(&f.teacher, &share, 2, true, other_ver_id).await,
        "42501",
    );

    let restrict = |blocked: bool, version_num: i64| async move {
        f.rpc(
            &f.client,
            "set_company_lecturer_block",
            &[
                q(&f.org),
                q(&f.teacher),
                blocked.to_string(),
                version_num.to_string(),
            ],
        )
        .await
    };
    assert_eq!(restrict(true, 0).await?["blocked"], true);
    assert_eq!(
        f.sql(&format!(
            "select status from public.job_claims where id={}",
            q(&f.claim)
        ))
        .await?,
        "confirmed"
    );
    assert_rejects(
        read_file(&f.teacher, &share, 2, true, file_ver_id).await,
        "42501",
    );
    let learner_view = view(&f.learner, None).await?;
    assert!(
        !learner_view["targets"]
            .as_array()
            .expect("targets")
            .iter()
            .any(|t| {
                t["course_id"].as_str() == Some(f.run.as_str())
                    && t["teacher_id"].as_str() == Some(f.teacher.as_str())
            })
    );
    let entry_row = learner_view["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .find(|entry| entry["id"].as_str() == Some(id.as_str()))
        .expect("entry");
    assert!(
        entry_row["shares"]
            .as_array()
            .expect("shares")
            .iter()
            .any(|receipt| receipt["id"].as_str() == Some(share.as_str()))
    );
    assert_eq!(
        read_file(&f.learner, &id, 2, false, file_ver_id).await?["name"],
        filename
    );
    assert_rejects(
        edit(&f.learner, "share", recipient.clone(), 2).await,
        "42501",
    );
    assert_eq!(restrict(false, 1).await?["blocked"], false);
    assert_eq!(
        read_file(&f.teacher, &share, 2, true, file_ver_id).await?["sha256"],
        hash
    );

    let mut updated_text = text.clone();
    updated_text["body"] = json!("Edited text retains evidence");
    edit(&f.learner, "save", updated_text, 2).await?;
    assert_eq!(
        read_file(&f.learner, &id, 3, false, file_ver_id).await?["name"],
        filename
    );
    edit(&f.learner, "unlink", version.clone(), 3).await?;
    assert_rejects(
        read_file(&f.learner, &id, 4, false, file_ver_id).await,
        "42501",
    );
    assert_eq!(
        read_file(&f.teacher, &share, 2, true, file_ver_id).await?["name"],
        filename
    );
    edit(&f.learner, "revoke", json!({"share_id": share}), 0).await?;
    assert_rejects(
        read_file(&f.teacher, &share, 2, true, file_ver_id).await,
        "42501",
    );
    edit(&f.learner, "link", version, 4).await?;
    let next_share = edit(&f.learner, "share", recipient, 5).await?["share_id"]
        .as_str()
        .expect("next_share")
        .to_owned();
    edit(&f.learner, "archive", json!({"state_revision": 0}), 5).await?;
    assert_rejects(
        read_file(&f.teacher, &next_share, 5, true, file_ver_id).await,
        "42501",
    );
    assert_rejects(
        read_file(&f.learner, &id, 5, false, file_ver_id).await,
        "42501",
    );
    edit(&f.learner, "restore", json!({"state_revision": 1}), 5).await?;
    assert_eq!(
        read_file(&f.learner, &id, 5, false, file_ver_id).await?["name"],
        filename
    );
    assert_rejects(
        read_file(&f.teacher, &next_share, 5, true, file_ver_id).await,
        "42501",
    );
    edit(&f.learner, "archive", json!({"state_revision": 2}), 5).await?;
    edit(
        &f.learner,
        "delete",
        json!({"state_revision": 3, "title": text["title"]}),
        5,
    )
    .await?;
    assert_eq!(
        f.sql(&format!(
            "select count(*) from private.learning_portfolio_evidence where entry_id={}",
            q(&id)
        ))
        .await?,
        "0"
    );
    Ok(())
}

async fn check_course_timeline(f: &Fixture) -> Result<(), QaError> {
    let older = random_uuid();
    let later = random_uuid();
    f.sql(&format!(
        "insert into public.audit_events (id,actor_id,resource_id,action,created_at,details) values\n          ({},{},{},'course.run.saved','2030-01-01','{{\"private_note\":\"Fictional scope\"}}'),\n          ({},{},{},'course.class.changed','2030-02-01','{{\"identity\":\"Fictional learner\"}}'),\n          ({},{},{},'course.enrolment.changed','2030-03-01','{{}}'),\n          ({},{},{},'course.run.saved','2030-03-01','{{}}');",
        q(&older),
        q(&f.admin),
        q(&f.run),
        q(&later),
        q(&f.admin),
        q(&f.run),
        q(&random_uuid()),
        q(&f.admin),
        q(&f.run),
        q(&random_uuid()),
        q(&f.admin),
        q(&random_uuid()),
    ))
    .await?;

    let history = |who: &str, course_id: &str| {
        let who = who.to_owned();
        let course_id = course_id.to_owned();
        async move { f.rpc(&who, "course_timeline", &[q(&course_id)]).await }
    };

    let milestones = history(&f.admin, &f.run).await?;
    let m_arr = milestones.as_array().expect("milestones");
    let tail: Vec<Value> = m_arr[m_arr.len() - 2..]
        .iter()
        .map(|row| json!({"id": row["id"], "kind": row["kind"]}))
        .collect();
    assert_eq!(
        tail,
        vec![
            json!({"id": older, "kind": "updated"}),
            json!({"id": later, "kind": "class"}),
        ]
    );
    assert_eq!(
        sorted_keys(m_arr.last().expect("last milestone")),
        vec!["at", "id", "kind"]
    );
    let milestones_str = serde_json::to_string(&milestones)?;
    assert!(
        !milestones_str.contains("Fictional scope")
            && !milestones_str.contains("Fictional learner")
            && !milestones_str.contains("enrolment"),
        "unexpected disclosure in {milestones_str}"
    );
    assert_eq!(history(&f.teacher, &f.run).await?, milestones);
    for who in [&f.client, &f.learner] {
        assert_rejects(history(who, &f.run).await, "42501");
    }
    assert_rejects(history(&f.teacher, &random_uuid()).await, "42501");

    let unassigned = random_uuid();
    f.sql(&format!(
        "insert into public.course_runs (id,template_id,published) values ({},{},true);\n            insert into public.audit_events (actor_id,resource_id,action) values ({},{},'course.class.changed');",
        q(&unassigned),
        q(&f.template),
        q(&f.admin),
        q(&unassigned),
    ))
    .await?;
    assert_eq!(
        history(&f.admin, &unassigned)
            .await?
            .as_array()
            .expect("milestones")
            .iter()
            .map(|r| r["kind"].clone())
            .collect::<Vec<_>>(),
        vec![json!("class")]
    );
    assert_rejects(history(&f.teacher, &unassigned).await, "42501");

    f.sql(&format!(
        "insert into public.course_sessions(course_run_id,starts_at,ends_at)\n          values ({},now()+interval '1 day',now()+interval '25 hours')",
        q(&unassigned)
    ))
    .await?;
    let visibility = |published: bool, archived: bool| {
        let unassigned = unassigned.clone();
        async move {
            f.actor(
                &f.admin,
                &format!(
                    "select public.set_course_visibility({},{published},{archived});",
                    q(&unassigned)
                ),
            )
            .await
        }
    };
    visibility(false, false).await?;
    visibility(false, false).await?;
    visibility(true, false).await?;
    visibility(true, true).await?;
    assert_rejects(history(&f.admin, &unassigned).await, "42501");
    visibility(true, false).await?;
    assert_eq!(
        history(&f.admin, &unassigned)
            .await?
            .as_array()
            .expect("milestones")
            .iter()
            .map(|r| r["kind"].clone())
            .collect::<Vec<_>>(),
        vec![
            json!("class"),
            json!("unpublished"),
            json!("published"),
            json!("archived"),
            json!("restored"),
        ]
    );

    let allocation = random_uuid();
    f.sql(&format!(
        "insert into public.claim_events(id,claim_id,actor_id,event_type)\n           values ({},{},{},'confirmed')",
        q(&allocation),
        q(&f.claim),
        q(&f.admin),
    ))
    .await?;
    let instructor_events: Vec<Value> = history(&f.admin, &f.run)
        .await?
        .as_array()
        .expect("milestones")
        .iter()
        .filter(|row| {
            row["kind"]
                .as_str()
                .is_some_and(|k| k.starts_with("instructor_"))
        })
        .map(|row| json!({"id": row["id"], "kind": row["kind"]}))
        .collect();
    assert_eq!(
        instructor_events,
        vec![json!({"id": allocation, "kind": "instructor_confirmed"})]
    );
    assert_eq!(history(&f.teacher, &f.run).await?, milestones);
    assert!(
        !history(&f.admin, &unassigned)
            .await?
            .as_array()
            .expect("milestones")
            .iter()
            .any(|row| row["id"].as_str() == Some(allocation.as_str()))
    );
    Ok(())
}

async fn check_lti_registration_and_launch(f: &Fixture) -> Result<(), QaError> {
    let deployment = random_uuid();
    let manager_session = random_uuid();
    let learner_session = random_uuid();
    let other_session = random_uuid();
    let teacher_session = random_uuid();
    let proof = random_uuid();
    let login = "https://lti-fixture.example.invalid/login";
    let target = "https://lti-fixture.example.invalid/resource";
    let redirect = "https://lti-fixture.example.invalid/receive";
    let client_id = "fictional-lti-tool";

    f.sql(&format!(
        "create table if not exists auth.sessions(id uuid primary key, user_id uuid, not_after timestamptz);\n          insert into auth.sessions(id,user_id) values\n            ({},{}),({},{}),\n            ({},{}),({},{});",
        q(&manager_session),
        q(&f.admin),
        q(&learner_session),
        q(&f.learner),
        q(&other_session),
        q(&f.learner),
        q(&teacher_session),
        q(&f.teacher),
    ))
    .await?;

    let invoke = |who: &str, session: &str, name: &str, args: &[String]| {
        let claims = json!({
            "sub": who,
            "role": "authenticated",
            "aal": "aal1",
            "session_id": session,
        })
        .to_string();
        let rpc_path = format!("/rpc/{name}");
        let sql_text = format!(
            "\n          begin; set local role authenticated;\n          set local request.jwt.claims={};\n          set local request.path={}; set local request.method='POST';\n          set local request.headers='{{}}'; select public.require_portal_access();\n          select to_jsonb(public.{name}({})); commit;\n        ",
            q(&claims),
            q(&rpc_path),
            args.join(","),
        );
        async move { f.sql_json(&sql_text).await }
    };
    let register = |who: &str, session: &str, version: i64, actually_login: &str, active: bool| {
        let args = vec![
            q(&deployment),
            q(&f.run),
            q("Fictional LTI resource"),
            q(client_id),
            q(actually_login),
            q(redirect),
            q(target),
            active.to_string(),
            version.to_string(),
        ];
        invoke(who, session, "save_course_lti_tool", &args)
    };
    let start = |who: &str, session: &str| {
        let args = vec![q(&deployment), q(&proof)];
        invoke(who, session, "prepare_lti_launch", &args)
    };
    let finish = |who: &str,
                  session: &str,
                  ready: &Value,
                  browser: &str,
                  destination: &str,
                  nonce: &str,
                  state: &str| {
        let args = vec![
            q(ready["login_hint"].as_str().expect("login_hint")),
            q(ready["message_hint"].as_str().expect("message_hint")),
            q(browser),
            q(client_id),
            q(destination),
            q(nonce),
            q(state),
        ];
        invoke(who, session, "consume_lti_launch", &args)
    };
    let toggle = |enabled: bool| async move {
        let settings = f.rpc(&f.admin, "company_premium_settings", &[]).await?;
        let row = settings
            .as_array()
            .expect("settings")
            .iter()
            .find(|r| r["organisation_id"].as_str() == Some(f.org.as_str()))
            .expect("org row");
        let version = row["version"].as_i64().expect("version");
        f.rpc(
            &f.admin,
            "set_company_premium",
            &[
                q(&f.org),
                enabled.to_string(),
                version.to_string(),
                q(&random_uuid()),
            ],
        )
        .await?;
        Ok::<(), QaError>(())
    };

    toggle(false).await?;
    assert_rejects(
        register(&f.learner, &learner_session, 0, login, true).await,
        "42501",
    );
    assert_rejects(
        register(
            &f.admin,
            &manager_session,
            0,
            "https://other-invalid.example@fixture.example.invalid/login",
            true,
        )
        .await,
        "22023",
    );
    assert_eq!(
        register(&f.admin, &manager_session, 0, login, true).await?,
        1
    );
    assert_rejects(
        register(&f.admin, &manager_session, 0, login, true).await,
        "PT409",
    );
    let learner_tools = invoke(
        &f.learner,
        &learner_session,
        "course_lti_tools",
        &[q(&f.run)],
    )
    .await?;
    assert_eq!(learner_tools["can_manage"], false);
    assert_eq!(learner_tools["can_launch"], true);
    assert!(
        !learner_tools["tools"][0]
            .as_object()
            .expect("tool object")
            .contains_key("redirect_uri")
    );
    assert_rejects(start(&f.admin, &manager_session).await, "42501");
    let ready = start(&f.learner, &learner_session).await?;
    assert_eq!(ready["target_uri"], target);
    assert_rejects(
        finish(
            &f.learner,
            &other_session,
            &ready,
            &proof,
            redirect,
            "fixture-nonce",
            "fixture-state",
        )
        .await,
        "42501",
    );
    assert_rejects(
        finish(
            &f.teacher,
            &teacher_session,
            &ready,
            &proof,
            redirect,
            "fixture-nonce",
            "fixture-state",
        )
        .await,
        "42501",
    );
    assert_rejects(
        finish(
            &f.learner,
            &learner_session,
            &ready,
            &random_uuid(),
            redirect,
            "fixture-nonce",
            "fixture-state",
        )
        .await,
        "42501",
    );
    assert_rejects(
        finish(
            &f.learner,
            &learner_session,
            &ready,
            &proof,
            target,
            "fixture-nonce",
            "fixture-state",
        )
        .await,
        "42501",
    );

    let (sub_a, sub_b) = tokio::join!(
        finish(
            &f.learner,
            &learner_session,
            &ready,
            &proof,
            redirect,
            "fixture-nonce",
            "fixture-state",
        ),
        finish(
            &f.learner,
            &learner_session,
            &ready,
            &proof,
            redirect,
            "fixture-nonce",
            "fixture-state",
        ),
    );
    let launched = match (sub_a, sub_b) {
        (Ok(v), Err(_)) | (Err(_), Ok(v)) => v,
        (Ok(_), Ok(_)) => return Err(QaError::new("expected one concurrent launch to fail")),
        (Err(e1), Err(e2)) => return Err(QaError::new(format!("both failed: {e1}; {e2}"))),
    };
    assert_eq!(launched["role"], "Learner");
    assert_ne!(launched["subject"], f.learner);
    assert_ne!(launched["context_id"], f.run);

    let next = start(&f.learner, &learner_session).await?;
    assert_rejects(
        finish(
            &f.learner,
            &learner_session,
            &next,
            &proof,
            redirect,
            "fixture-nonce",
            "fixture-state",
        )
        .await,
        "PT409",
    );
    assert_rejects(
        finish(
            &f.learner,
            &learner_session,
            &next,
            &proof,
            redirect,
            "fresh-nonce",
            "fixture-state",
        )
        .await,
        "PT409",
    );
    let fresh = finish(
        &f.learner,
        &learner_session,
        &next,
        &proof,
        redirect,
        "fresh-nonce",
        "fresh-state",
    )
    .await?;
    assert_eq!(fresh["subject"], launched["subject"]);
    assert!(
        !fresh
            .as_object()
            .expect("fresh")
            .contains_key("ags_enabled")
    );
    assert!(
        !fresh
            .as_object()
            .expect("fresh")
            .contains_key("nrps_enabled")
    );
    assert_rejects(
        invoke(
            &f.teacher,
            &teacher_session,
            "prepare_lti_placement",
            &[
                q(&deployment),
                q(&proof),
                "null".to_owned(),
                q("https://fixture-portal.example.invalid"),
            ],
        )
        .await,
        "42501",
    );

    let key = generate_rsa_jwk("fictional-lti-key")?;
    let configure =
        |who: &str, session: &str, version: i64, public_key: Option<&Value>, nrps: bool| {
            let key_arg = public_key
                .map(|k| q(&k.to_string()))
                .unwrap_or_else(|| "null".to_owned());
            let args = vec![
                q(&deployment),
                version.to_string(),
                key_arg,
                nrps.to_string(),
            ];
            invoke(who, session, "configure_course_lti_advantage", &args)
        };
    let roster_scope = "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
    let tool_rpc = |name: &str, args: &[String]| {
        let rpc_path = format!("/rpc/{name}");
        let sql_text = format!(
            "\n          begin; set local role service_role;\n          set local request.path={}; set local request.method='POST';\n          set local request.headers='{{}}'; select public.require_portal_access();\n          select coalesce(to_jsonb(public.{name}({})),'null'::jsonb); commit;\n        ",
            q(&rpc_path),
            args.join(","),
        );
        async move { f.sql_json(&sql_text).await }
    };
    let issue = |assertion: &str, scopes: &str| {
        let args = vec![
            q(&deployment),
            "2".to_owned(),
            q(assertion),
            "now()+interval '4 minutes'".to_owned(),
            format!("array[{}]", q(scopes)),
        ];
        tool_rpc("lti_issue_service_token", &args)
    };
    let roster = |token: &str, id: &str, role: Option<&str>, after: Option<&str>, limit: i64| {
        let args = vec![
            q(id),
            q(token),
            role.map(q).unwrap_or_else(|| "null".to_owned()),
            after.map(q).unwrap_or_else(|| "null".to_owned()),
            limit.to_string(),
        ];
        tool_rpc("lti_course_memberships", &args)
    };

    assert_rejects(
        configure(&f.admin, &manager_session, 1, Some(&key), true).await,
        "42501",
    );
    toggle(true).await?;
    assert_rejects(
        configure(&f.learner, &learner_session, 1, Some(&key), true).await,
        "42501",
    );
    let mut bad_key = key.clone();
    bad_key["d"] = json!("private-parameter");
    assert_rejects(
        configure(&f.admin, &manager_session, 1, Some(&bad_key), true).await,
        "22023",
    );
    assert_eq!(
        configure(&f.admin, &manager_session, 1, Some(&key), true).await?,
        2
    );
    assert_rejects(
        configure(&f.admin, &manager_session, 1, Some(&key), true).await,
        "PT409",
    );
    assert!(
        !invoke(
            &f.learner,
            &learner_session,
            "course_lti_tools",
            &[q(&f.run)]
        )
        .await?["tools"][0]
            .as_object()
            .expect("tool object")
            .contains_key("tool_public_key")
    );
    let enabled = start(&f.learner, &learner_session).await?;
    let roster_launch = finish(
        &f.learner,
        &learner_session,
        &enabled,
        &proof,
        redirect,
        "roster-nonce",
        "roster-state",
    )
    .await?;
    assert_eq!(roster_launch["nrps_enabled"], true);
    assert_eq!(roster_launch["subject"], launched["subject"]);
    assert_eq!(
        tool_rpc(
            "lti_service_registration",
            &[q(client_id), "null".to_owned()]
        )
        .await?,
        json!({"id": deployment, "version": 2, "key": key})
    );
    assert_rejects(
        invoke(
            &f.admin,
            &manager_session,
            "lti_service_registration",
            &[q(client_id), q(&deployment)],
        )
        .await,
        "42501",
    );
    assert_rejects(issue("wrong-scope", "fictional.scope").await, "22023");
    let token_val = issue("fixture-assertion", roster_scope).await?;
    assert_hex64(&token_val);
    let token = token_val.as_str().expect("token");
    assert_rejects(issue("fixture-assertion", roster_scope).await, "42501");
    assert_rejects(
        roster(token, &random_uuid(), None, None, 100).await,
        "42501",
    );
    assert_rejects(
        roster(&"0".repeat(64), &deployment, None, None, 100).await,
        "42501",
    );
    let membership = roster(token, &deployment, None, None, 100).await?;
    assert_eq!(membership["context_id"], launched["context_id"]);
    let members = membership["members"].as_array().expect("members");
    assert_eq!(members.len(), 4);
    assert!(members.iter().any(|m| m["user_id"] == launched["subject"]));
    assert!(
        members
            .iter()
            .all(|m| sorted_keys(m) == vec!["roles", "status", "user_id"])
    );
    assert!(!serde_json::to_string(&membership)?.contains(&f.learner));
    assert_eq!(
        roster(token, &deployment, Some("Instructor"), None, 100).await?["members"]
            .as_array()
            .expect("members")
            .len(),
        1
    );
    let first_page = roster(token, &deployment, Some("Learner"), None, 1).await?;
    assert_eq!(first_page["members"].as_array().expect("members").len(), 2);
    let after_id = first_page["members"][0]["user_id"]
        .as_str()
        .expect("user_id");
    let second_page = roster(token, &deployment, Some("Learner"), Some(after_id), 1).await?;
    assert_eq!(
        second_page["members"][0]["user_id"],
        first_page["members"][1]["user_id"]
    );
    f.sql(&format!(
        "update private.lti_service_tokens set expires_at=now()-interval '1 minute'\n            where token_hash=extensions.digest({},'sha256')",
        q(token)
    ))
    .await?;
    assert_rejects(roster(token, &deployment, None, None, 100).await, "42501");

    let before_revision = issue("before-revision", roster_scope)
        .await?
        .as_str()
        .expect("token")
        .to_owned();
    let picker = "https://lti-fixture.example.invalid/select";
    let configure_picker = |who: &str, session: &str, version: i64, uri: Option<&str>| {
        let uri_arg = uri.map(q).unwrap_or_else(|| "null".to_owned());
        let args = vec![q(&deployment), version.to_string(), uri_arg];
        invoke(who, session, "configure_course_lti_deep_link", &args)
    };
    let prepare = |who: &str, session: &str, resource: Option<&str>, origin: Option<&str>| {
        let args = vec![
            q(&deployment),
            q(&proof),
            resource.map(q).unwrap_or_else(|| "null".to_owned()),
            origin.map(q).unwrap_or_else(|| "null".to_owned()),
        ];
        invoke(who, session, "prepare_lti_placement", &args)
    };
    let apply_link = |who: &str, session: &str, id: &str, action_name: &str| {
        invoke(
            who,
            session,
            "lti_deep_link_review",
            &[q(id), q(action_name)],
        )
    };
    let return_selection = |choice: &Value, item: Option<&Value>, revision: i64| {
        let item_arg = item
            .map(|v| q(&v.to_string()))
            .unwrap_or_else(|| "null".to_owned());
        let args = vec![
            q(&deployment),
            revision.to_string(),
            q(choice["deep_link_data"].as_str().expect("deep_link_data")),
            item_arg,
        ];
        tool_rpc("receive_lti_deep_link", &args)
    };

    let portal_origin = "https://fixture-portal.example.invalid";
    assert_rejects(
        configure_picker(&f.learner, &learner_session, 2, Some(picker)).await,
        "42501",
    );
    assert_rejects(
        configure_picker(
            &f.admin,
            &manager_session,
            2,
            Some("http://fixture.invalid/select"),
        )
        .await,
        "22023",
    );
    assert_eq!(
        configure_picker(&f.admin, &manager_session, 2, Some(picker)).await?,
        3
    );
    assert_rejects(
        prepare(&f.learner, &learner_session, None, Some(portal_origin)).await,
        "42501",
    );
    let selection = prepare(&f.teacher, &teacher_session, None, Some(portal_origin)).await?;
    assert_eq!(selection["target_uri"], picker);
    let choice = finish(
        &f.teacher,
        &teacher_session,
        &selection,
        &proof,
        redirect,
        "pick-content",
        "pick-content",
    )
    .await?;
    assert_eq!(choice["role"], "Instructor");
    assert_hex64(&choice["deep_link_data"]);
    assert_eq!(choice["target_uri"], picker);

    let link = json!({
        "title": "Fictional selected activity",
        "url": "https://lti-fixture.example.invalid/activities/unit-2",
        "custom": {"chapter": "2"},
    });
    let mut bad_url_link = link.clone();
    bad_url_link["url"] = json!("https://foreign.example.invalid/activity");
    assert_rejects(
        return_selection(&choice, Some(&bad_url_link), 3).await,
        "22023",
    );
    let mut bad_custom_link = link.clone();
    bad_custom_link["custom"] = json!({"invalid": 42});
    assert_rejects(
        return_selection(&choice, Some(&bad_custom_link), 3).await,
        "22023",
    );
    let mut denied_line_item = link.clone();
    denied_line_item["lineItem"] = json!({"scoreMaximum": 15});
    assert_rejects(
        return_selection(&choice, Some(&denied_line_item), 3).await,
        "42501",
    );
    let received = return_selection(&choice, Some(&link), 3).await?;
    assert_eq!(received["origin"], portal_origin);
    assert_rejects(return_selection(&choice, Some(&link), 3).await, "42501");

    let received_id = received["id"].as_str().expect("received id");
    assert_rejects(
        apply_link(&f.learner, &learner_session, received_id, "read").await,
        "42501",
    );
    assert_rejects(
        apply_link(&f.admin, &manager_session, received_id, "publish").await,
        "42501",
    );
    assert_rejects(
        prepare(&f.learner, &learner_session, Some(received_id), None).await,
        "42501",
    );
    let draft_link = apply_link(&f.teacher, &teacher_session, received_id, "read").await?;
    assert_eq!(draft_link["title"], link["title"]);
    assert_eq!(draft_link["published"], false);
    assert_eq!(
        apply_link(&f.teacher, &teacher_session, received_id, "publish").await?["published"],
        true
    );
    assert_eq!(
        apply_link(&f.teacher, &teacher_session, received_id, "publish").await?["published"],
        true
    );
    let available = invoke(
        &f.learner,
        &learner_session,
        "course_lti_tools",
        &[q(&f.run)],
    )
    .await?;
    assert_eq!(
        available["tools"][0]["links"],
        json!([{"id": received_id, "title": link["title"]}])
    );
    assert_eq!(available["tools"][0]["can_select"], false);
    let link_hint = prepare(&f.learner, &learner_session, Some(received_id), None).await?;
    assert_eq!(link_hint["target_uri"], link["url"]);
    let opened_link = finish(
        &f.learner,
        &learner_session,
        &link_hint,
        &proof,
        redirect,
        "use-link",
        "use-link",
    )
    .await?;
    assert_eq!(opened_link["target_uri"], link["url"]);
    assert_eq!(opened_link["id"], deployment);
    assert_eq!(opened_link["resource_link_id"], received["id"]);
    assert_eq!(opened_link["subject"], launched["subject"]);
    assert_eq!(opened_link["resource_custom"], link["custom"]);

    let resource_token = tool_rpc(
        "lti_issue_service_token",
        &[
            q(&deployment),
            "3".to_owned(),
            q("bound-resource"),
            "now()+interval '4 minutes'".to_owned(),
            format!("array[{}]", q(roster_scope)),
        ],
    )
    .await?
    .as_str()
    .expect("resource_token")
    .to_owned();
    let link_roster = |link_id: &str| {
        let args = vec![
            q(&deployment),
            q(&resource_token),
            "null".to_owned(),
            "null".to_owned(),
            "100".to_owned(),
            q(link_id),
        ];
        tool_rpc("lti_resource_memberships", &args)
    };
    assert_eq!(
        link_roster(received_id).await?["resource_custom"],
        link["custom"]
    );
    assert_eq!(link_roster(&random_uuid()).await?, Value::Null);
    let withdrawn_link_hint =
        prepare(&f.learner, &learner_session, Some(received_id), None).await?;
    let withdrawn = apply_link(&f.teacher, &teacher_session, received_id, "withdraw").await?;
    assert_eq!(withdrawn["run_id"], f.run);
    assert_eq!(link_roster(received_id).await?, Value::Null);
    assert_rejects(
        finish(
            &f.learner,
            &learner_session,
            &withdrawn_link_hint,
            &proof,
            redirect,
            "withdrawn",
            "withdrawn",
        )
        .await,
        "42501",
    );
    assert_rejects(
        prepare(&f.learner, &learner_session, Some(received_id), None).await,
        "42501",
    );

    let withheld = start(&f.learner, &learner_session).await?;
    assert_eq!(
        register(&f.admin, &manager_session, 3, login, false).await?,
        4
    );
    assert_rejects(
        roster(&before_revision, &deployment, None, None, 100).await,
        "42501",
    );
    assert_rejects(
        finish(
            &f.learner,
            &learner_session,
            &withheld,
            &proof,
            redirect,
            "fixture-nonce",
            "fixture-state",
        )
        .await,
        "42501",
    );
    assert_rejects(start(&f.learner, &learner_session).await, "42501");
    assert_eq!(
        register(&f.admin, &manager_session, 4, login, true).await?,
        5
    );
    assert_rejects(
        roster(&before_revision, &deployment, None, None, 100).await,
        "42501",
    );

    let enable_grades = |who: &str, session: &str, revision: i64, enabled: bool| {
        invoke(
            who,
            session,
            "configure_course_lti_ags",
            &[q(&deployment), revision.to_string(), enabled.to_string()],
        )
    };
    let grade_scope =
        |scope: &str| format!("https://purl.imsglobal.org/spec/lti-ags/scope/{scope}");
    let issue_grades = |scopes: &[&str], revision: i64| {
        let scopes_arr = scopes
            .iter()
            .map(|s| q(&grade_scope(s)))
            .collect::<Vec<_>>()
            .join(",");
        let args = vec![
            q(&deployment),
            revision.to_string(),
            q(&random_uuid()),
            "now()+interval '4 minutes'".to_owned(),
            format!("array[{scopes_arr}]"),
        ];
        tool_rpc("lti_issue_service_token", &args)
    };
    let grades = |credential: &str, command: &str, item: Option<&str>, input: Value, id: &str| {
        let input_str = serde_json::to_string(&input).expect("json");
        let args = vec![
            q(id),
            q(credential),
            q(command),
            item.map(q).unwrap_or_else(|| "null".to_owned()),
            q(&input_str),
        ];
        tool_rpc("lti_ags_service", &args)
    };
    let read_ledger = |who: &str, session: &str| {
        invoke(
            who,
            session,
            "course_lti_ags_grades",
            &[q(&deployment), "null".to_owned(), "10".to_owned()],
        )
    };

    assert_rejects(issue_grades(&["lineitem"], 5).await, "42501");
    assert_rejects(
        enable_grades(&f.learner, &learner_session, 5, true).await,
        "42501",
    );
    assert_eq!(enable_grades(&f.admin, &manager_session, 5, true).await?, 6);
    assert_rejects(
        enable_grades(&f.admin, &manager_session, 5, false).await,
        "PT409",
    );
    let grade_token = issue_grades(&["lineitem", "result.readonly", "score"], 6)
        .await?
        .as_str()
        .expect("grade_token")
        .to_owned();
    let read_token = issue_grades(&["lineitem.readonly"], 6)
        .await?
        .as_str()
        .expect("read_token")
        .to_owned();
    assert_rejects(
        grades(
            &read_token,
            "create",
            None,
            json!({"label": "Denied", "scoreMaximum": 5}),
            &deployment,
        )
        .await,
        "42501",
    );
    assert_rejects(
        grades(&grade_token, "list", None, json!({}), &random_uuid()).await,
        "42501",
    );
    assert_rejects(
        grades(
            &grade_token,
            "create",
            None,
            json!({"label": "Foreign link", "scoreMaximum": 10, "resourceLinkId": random_uuid()}),
            &deployment,
        )
        .await,
        "PT404",
    );

    let graded_hint = prepare(&f.teacher, &teacher_session, None, Some(portal_origin)).await?;
    let graded_pick = finish(
        &f.teacher,
        &teacher_session,
        &graded_hint,
        &proof,
        redirect,
        "graded-selection",
        "graded-selection",
    )
    .await?;
    assert_eq!(graded_pick["ags_enabled"], true);
    let declaration = json!({
        "scoreMaximum": 12.5,
        "resourceId": "fixture-graded-placement",
        "tag": "first-review",
        "gradesReleased": true,
    });
    let mut bad_decl_link = link.clone();
    let mut bad_decl = declaration.clone();
    bad_decl["scoreMaximum"] = json!(-2);
    bad_decl_link["lineItem"] = bad_decl;
    assert_rejects(
        return_selection(&graded_pick, Some(&bad_decl_link), 6).await,
        "22023",
    );
    let mut decl_link = link.clone();
    decl_link["lineItem"] = declaration.clone();
    let graded_link = return_selection(&graded_pick, Some(&decl_link), 6).await?;
    let graded_link_id = graded_link["id"].as_str().expect("graded_link id");
    assert_eq!(
        apply_link(&f.teacher, &teacher_session, graded_link_id, "read").await?["line_item"],
        json!({"label": link["title"], "maximum": 12.5})
    );
    assert_eq!(
        grades(
            &read_token,
            "list",
            None,
            json!({"resource_id": declaration["resourceId"]}),
            &deployment,
        )
        .await?,
        json!([])
    );
    assert_eq!(
        apply_link(&f.teacher, &teacher_session, graded_link_id, "publish").await?["published"],
        true
    );
    assert_eq!(
        apply_link(&f.teacher, &teacher_session, graded_link_id, "publish").await?["published"],
        true
    );
    let declared_list = grades(
        &read_token,
        "list",
        None,
        json!({"resource_id": declaration["resourceId"]}),
        &deployment,
    )
    .await?;
    let declared_item = &declared_list.as_array().expect("list")[0];
    assert_eq!(declared_item["label"], link["title"]);
    assert_eq!(declared_item["scoreMaximum"], 12.5);
    assert_eq!(declared_item["resourceLinkId"], graded_link["id"]);
    assert_eq!(declared_item["tag"], declaration["tag"]);
    assert!(
        !declared_item
            .as_object()
            .expect("declared_item")
            .contains_key("gradesReleased")
    );
    let chosen_link = prepare(&f.learner, &learner_session, Some(graded_link_id), None).await?;
    let graded_resource = finish(
        &f.learner,
        &learner_session,
        &chosen_link,
        &proof,
        redirect,
        "graded-resource",
        "graded-resource",
    )
    .await?;
    assert_eq!(graded_resource["ags_lineitem"], declared_item["id"]);

    let item = grades(
        &grade_token,
        "create",
        None,
        json!({
            "label": "Fictional skills check",
            "scoreMaximum": 20,
            "resourceLinkId": deployment,
            "resourceId": "worksheet",
            "tag": "lab",
        }),
        &deployment,
    )
    .await?;
    let item_id = item["id"].as_str().expect("item id");
    assert_eq!(
        grades(&read_token, "read", Some(item_id), json!({}), &deployment).await?["label"],
        "Fictional skills check"
    );
    assert_eq!(
        grades(
            &read_token,
            "list",
            None,
            json!({"resource_id": "worksheet", "tag": "lab"}),
            &deployment,
        )
        .await?,
        json!([item])
    );

    let with_grades = start(&f.learner, &learner_session).await?;
    let grade_launch = finish(
        &f.learner,
        &learner_session,
        &with_grades,
        &proof,
        redirect,
        "ags-launch-nonce",
        "ags-launch-state",
    )
    .await?;
    assert_eq!(grade_launch["ags_enabled"], true);
    assert_eq!(grade_launch["ags_lineitem"], item["id"]);
    assert_eq!(
        invoke(
            &f.teacher,
            &teacher_session,
            "course_lti_tools",
            &[q(&f.run)]
        )
        .await?["tools"][0]["view_grades"],
        true
    );
    assert_eq!(
        invoke(
            &f.learner,
            &learner_session,
            "course_lti_tools",
            &[q(&f.run)]
        )
        .await?["tools"][0]["view_grades"],
        false
    );

    let timestamp = now_ms() - 20_000;
    let submission = |offset: i64, extra: Value| -> Result<Value, QaError> {
        let mut obj = json!({
            "timestamp": format_utc_millis(timestamp + offset)?,
            "userId": launched["subject"],
            "activityProgress": "Completed",
            "gradingProgress": "FullyGraded",
            "scoreGiven": 12,
            "scoreMaximum": 10,
        });
        if let (Some(dst), Some(src)) = (obj.as_object_mut(), extra.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        Ok(obj)
    };
    assert_rejects(
        grades(
            &read_token,
            "score",
            Some(item_id),
            submission(1000, json!({}))?,
            &deployment,
        )
        .await,
        "42501",
    );
    assert_rejects(
        grades(
            &grade_token,
            "score",
            Some(item_id),
            submission(1000, json!({"userId": random_uuid()}))?,
            &deployment,
        )
        .await,
        "PT404",
    );
    assert_eq!(
        grades(
            &grade_token,
            "score",
            Some(item_id),
            submission(1000, json!({}))?,
            &deployment,
        )
        .await?,
        true
    );
    assert_eq!(
        grades(
            &grade_token,
            "score",
            Some(item_id),
            submission(500, json!({"scoreGiven": 1}))?,
            &deployment,
        )
        .await?,
        true
    );
    assert_eq!(
        grades(
            &grade_token,
            "score",
            Some(item_id),
            submission(
                2000,
                json!({"gradingProgress": "PendingManual", "scoreGiven": 1})
            )?,
            &deployment,
        )
        .await?,
        true
    );
    assert_eq!(
        grades(
            &grade_token,
            "results",
            Some(item_id),
            json!({"user_id": launched["subject"]}),
            &deployment,
        )
        .await?,
        json!([{"userId": launched["subject"], "resultScore": 24.0, "resultMaximum": 20}])
    );
    assert_eq!(
        grades(
            &grade_token,
            "update",
            Some(item_id),
            json!({
                "label": "Fictional skills check",
                "scoreMaximum": 25,
                "resourceId": "worksheet",
                "tag": "lab",
            }),
            &deployment,
        )
        .await?["scoreMaximum"],
        25
    );
    assert_eq!(
        grades(
            &grade_token,
            "results",
            Some(item_id),
            json!({}),
            &deployment
        )
        .await?[0]["resultScore"]
            .as_f64(),
        Some(30.0)
    );
    let ledger = read_ledger(&f.teacher, &teacher_session).await?;
    let ledger_row = ledger
        .as_array()
        .expect("ledger")
        .iter()
        .find(|row| row["id"].as_str() == Some(item_id))
        .expect("ledger item");
    assert_eq!(ledger_row["results"][0]["score"].as_f64(), Some(30.0));
    assert_rejects(read_ledger(&f.learner, &learner_session).await, "42501");
    assert_eq!(
        grades(
            &grade_token,
            "score",
            Some(item_id),
            submission(3000, json!({"scoreGiven": null, "scoreMaximum": null}))?,
            &deployment,
        )
        .await?,
        true
    );
    assert_eq!(
        grades(
            &grade_token,
            "results",
            Some(item_id),
            json!({}),
            &deployment
        )
        .await?,
        json!([])
    );
    assert_eq!(
        grades(
            &grade_token,
            "delete",
            Some(item_id),
            json!({}),
            &deployment
        )
        .await?,
        true
    );
    assert_rejects(
        grades(&grade_token, "read", Some(item_id), json!({}), &deployment).await,
        "PT404",
    );
    assert_eq!(
        enable_grades(&f.admin, &manager_session, 6, false).await?,
        7
    );
    assert_rejects(
        grades(&grade_token, "list", None, json!({}), &deployment).await,
        "42501",
    );

    let begin_registration = |who: &str, session: &str, jwks: &str| {
        invoke(
            who,
            session,
            "lti_begin_dynamic_registration",
            &[
                q(&f.run),
                q("https://dynamic-fixture.example.invalid/register"),
                q(jwks),
                q(&key.to_string()),
                "false".to_owned(),
                "true".to_owned(),
            ],
        )
    };
    let expected_jwks = "https://dynamic-fixture.example.invalid/keys";
    let dynamic_metadata = json!({
        "title": "Fictional dynamically registered tool",
        "login": "https://dynamic-fixture.example.invalid/login",
        "redirect": "https://dynamic-fixture.example.invalid/response",
        "target": "https://dynamic-fixture.example.invalid/target",
        "jwks": expected_jwks,
        "picker": "https://dynamic-fixture.example.invalid/picker",
        "scopes": [roster_scope, grade_scope("score")],
    });
    let register_dynamic = |credential: &str, metadata: &Value| {
        tool_rpc(
            "lti_complete_dynamic_registration",
            &[q(credential), q(&metadata.to_string())],
        )
    };

    assert_rejects(
        begin_registration(&f.learner, &learner_session, expected_jwks).await,
        "42501",
    );
    assert_rejects(
        begin_registration(
            &f.admin,
            &manager_session,
            "https://unrelated.example.invalid/public",
        )
        .await,
        "22023",
    );
    let dynamic_grant_val = begin_registration(&f.admin, &manager_session, expected_jwks).await?;
    assert_hex64(&dynamic_grant_val);
    let dynamic_grant = dynamic_grant_val.as_str().expect("dynamic_grant");
    assert_rejects(
        invoke(
            &f.admin,
            &manager_session,
            "lti_complete_dynamic_registration",
            &[q(dynamic_grant), q(&dynamic_metadata.to_string())],
        )
        .await,
        "42501",
    );
    let mut bad_dyn_meta = dynamic_metadata.clone();
    bad_dyn_meta["redirect"] = json!("https://unrelated.example.invalid/response");
    assert_rejects(
        register_dynamic(dynamic_grant, &bad_dyn_meta).await,
        "22023",
    );
    let dynamic = register_dynamic(dynamic_grant, &dynamic_metadata).await?;
    assert_eq!(dynamic["scopes"], json!([grade_scope("score")]));
    assert_rejects(
        register_dynamic(dynamic_grant, &dynamic_metadata).await,
        "42501",
    );
    let dynamic_id = dynamic["id"].as_str().expect("dynamic id");
    let dynamic_client_id = dynamic["client_id"].as_str().expect("dynamic client_id");
    let admin_tools = invoke(&f.admin, &manager_session, "course_lti_tools", &[q(&f.run)]).await?;
    let draft_tool = admin_tools["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .find(|t| t["id"].as_str() == Some(dynamic_id))
        .expect("draft tool");
    assert_eq!(draft_tool["active"], false);
    assert_eq!(draft_tool["deep_link_uri"], dynamic_metadata["picker"]);
    assert!(
        !invoke(
            &f.learner,
            &learner_session,
            "course_lti_tools",
            &[q(&f.run)]
        )
        .await?["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .any(|t| t["id"].as_str() == Some(dynamic_id))
    );

    let dynamic_token = |scope: &str, version: i64| {
        tool_rpc(
            "lti_issue_service_token",
            &[
                q(dynamic_id),
                version.to_string(),
                q(&random_uuid()),
                "now()+interval '4 minutes'".to_owned(),
                format!("array[{}]", q(scope)),
            ],
        )
    };
    assert_rejects(dynamic_token(&grade_scope("score"), 1).await, "42501");
    assert_eq!(
        invoke(
            &f.admin,
            &manager_session,
            "save_course_lti_tool",
            &[
                q(dynamic_id),
                q(&f.run),
                q(dynamic_metadata["title"].as_str().expect("title")),
                q(dynamic_client_id),
                q(dynamic_metadata["login"].as_str().expect("login")),
                q(dynamic_metadata["redirect"].as_str().expect("redirect")),
                q(dynamic_metadata["target"].as_str().expect("target")),
                "true".to_owned(),
                "1".to_owned(),
            ],
        )
        .await?,
        2
    );
    assert_hex64(&dynamic_token(&grade_scope("score"), 2).await?);
    assert_rejects(dynamic_token(&grade_scope("lineitem"), 2).await, "42501");
    assert_rejects(dynamic_token(roster_scope, 2).await, "42501");
    let stranded_grant_val = begin_registration(&f.admin, &manager_session, expected_jwks).await?;
    let stranded_grant = stranded_grant_val.as_str().expect("stranded_grant");
    f.sql(&format!(
        "delete from auth.sessions where id={}",
        q(&manager_session)
    ))
    .await?;
    assert_rejects(
        register_dynamic(stranded_grant, &dynamic_metadata).await,
        "42501",
    );

    let before_downgrade = start(&f.learner, &learner_session).await?;
    toggle(false).await?;
    assert_eq!(
        invoke(
            &f.learner,
            &learner_session,
            "course_lti_tools",
            &[q(&f.run)]
        )
        .await?["tools"],
        json!([])
    );
    assert_rejects(start(&f.learner, &learner_session).await, "42501");
    assert_rejects(
        finish(
            &f.learner,
            &learner_session,
            &before_downgrade,
            &proof,
            redirect,
            "downgraded-nonce",
            "downgraded-state",
        )
        .await,
        "42501",
    );
    assert_rejects(read_ledger(&f.teacher, &teacher_session).await, "42501");
    toggle(true).await?;
    let stale_session = start(&f.learner, &learner_session).await?;
    f.sql(&format!(
        "delete from auth.sessions where id={}",
        q(&learner_session)
    ))
    .await?;
    assert_rejects(
        finish(
            &f.learner,
            &learner_session,
            &stale_session,
            &proof,
            redirect,
            "fixture-nonce",
            "fixture-state",
        )
        .await,
        "42501",
    );
    Ok(())
}

async fn check_weighted_gradebook(f: &Fixture) -> Result<(), QaError> {
    let assignment = random_uuid();
    let bonus = random_uuid();
    let main_attempt = random_uuid();
    let bonus_attempt = random_uuid();
    let levels: Vec<Value> = [0, 5, 8, 9, 10]
        .into_iter()
        .map(|points| json!({"label": points.to_string(), "points": points}))
        .collect();
    let rubric = serde_json::to_string(&json!([{"label": "Fictional score", "levels": levels}]))?;

    f.sql(&format!(
        "\n          insert into private.course_assignments(id,run_id,current_version,published_version)\n            values ({},{},1,1),({},{},1,1);\n          insert into private.course_assignment_definitions(assignment_id,version,title,instructions,due_at,max_attempts,rubric)\n            values ({},1,'Fictional graded work','Instructions',now(),2,{}),\n                   ({},1,'Fictional bonus work','Instructions',now(),2,{});\n          insert into private.course_assignment_attempts(id,assignment_id,assignment_version,user_id,attempt_no,file_name)\n            values ({},{},1,{},1,'fictional.pdf'),\n                   ({},{},1,{},1,'bonus.pdf');\n          insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)\n            values ({},1,'released','[9]','','private feedback'),\n                   ({},2,'draft','[5]','','private draft'),\n                   ({},1,'released','[5]','','private bonus feedback');\n          insert into private.course_timed_exams(run_id,title,visible_from,starts_at,ends_at,pass_percent)\n            values ({},'Fictional numeric exam',now()-interval '3 days',now()-interval '2 days',now()-interval '1 day',60);\n          insert into private.course_exam_results(run_id,participant_id,score) values ({},{},80);\n        ",
        q(&assignment),
        q(&f.run),
        q(&bonus),
        q(&f.run),
        q(&assignment),
        q(&rubric),
        q(&bonus),
        q(&rubric),
        q(&main_attempt),
        q(&assignment),
        q(&f.learner),
        q(&bonus_attempt),
        q(&bonus),
        q(&f.learner),
        q(&main_attempt),
        q(&main_attempt),
        q(&bonus_attempt),
        q(&f.run),
        q(&f.run),
        q(&f.learner),
    ))
    .await?;

    let read_weighted = |who: &str, target: Option<&str>, before: Option<i64>| {
        let who = who.to_owned();
        let args = vec![
            q(&f.run),
            target.map(q).unwrap_or_else(|| "null".to_owned()),
            before.map_or_else(|| "null".to_owned(), |b| b.to_string()),
        ];
        async move { f.rpc(&who, "course_weighted_gradebook", &args).await }
    };
    let change_weighted = |who: &str, action_name: &str, version: i64, payload: Value| {
        let who = who.to_owned();
        let action_name = action_name.to_owned();
        async move {
            let payload_str = serde_json::to_string(&payload)?;
            f.rpc(
                &who,
                "course_weighted_gradebook_command",
                &[
                    q(&f.run),
                    q(&action_name),
                    q(&payload_str),
                    version.to_string(),
                ],
            )
            .await
        }
    };

    let items = vec![
        json!({"key": "quiz", "weight": 40, "treatment": "required"}),
        json!({"key": assignment, "weight": 35, "treatment": "required"}),
        json!({"key": "exam", "weight": 25, "treatment": "required"}),
        json!({"key": bonus, "weight": 10, "treatment": "bonus"}),
    ];
    let policy = json!({
        "threshold": 47,
        "missing_required": "block",
        "separate_reviewer": true,
        "items": items,
    });

    assert_rejects(
        change_weighted(&f.learner, "policy", 0, policy.clone()).await,
        "42501",
    );
    assert_rejects(
        read_weighted(&f.client, Some(&f.learner), None).await,
        "42501",
    );
    assert_rejects(
        read_weighted(&f.second, Some(&f.learner), None).await,
        "42501",
    );
    let mut dup_items = items.clone();
    dup_items.push(items[0].clone());
    let mut bad_dup_policy = policy.clone();
    bad_dup_policy["items"] = Value::Array(dup_items);
    assert_rejects(
        change_weighted(&f.teacher, "policy", 0, bad_dup_policy).await,
        "22023",
    );
    let mut short_policy = policy.clone();
    short_policy["items"] = Value::Array(items[..2].to_vec());
    assert_rejects(
        change_weighted(&f.teacher, "policy", 0, short_policy).await,
        "22023",
    );
    assert_eq!(
        change_weighted(&f.teacher, "policy", 0, policy.clone()).await?,
        json!({"version": 1})
    );
    assert_rejects(
        change_weighted(&f.admin, "policy", 0, policy.clone()).await,
        "PT409",
    );

    let find_comp = |view: &Value, key: &str| -> Value {
        view["preview"]["components"]
            .as_array()
            .expect("components")
            .iter()
            .find(|c| c["key"].as_str() == Some(key))
            .cloned()
            .expect("component")
    };
    let staff_view = read_weighted(&f.teacher, Some(&f.learner), None).await?;
    assert_eq!(staff_view["preview"]["percent"], Value::Null);
    assert_eq!(
        json_as_f64(&find_comp(&staff_view, &assignment)["score"]),
        Some(90.0)
    );
    assert_eq!(find_comp(&staff_view, "exam")["status"], "missing");

    let exempt = json!({
        "user_id": f.learner,
        "key": "exam",
        "excused": true,
        "reason": "Fictional approved exemption",
        "expected_exemption": 0,
    });
    assert_eq!(
        change_weighted(&f.teacher, "exempt", 1, exempt.clone()).await?,
        json!({"version": 1})
    );
    assert_rejects(
        change_weighted(&f.teacher, "exempt", 1, exempt).await,
        "PT409",
    );

    let proposed = read_weighted(&f.teacher, Some(&f.learner), None).await?;
    let quiz_val = find_comp(&proposed, "quiz")["score"].clone();
    let quiz_f = json_as_f64(&quiz_val).expect("quiz score number");
    assert!(
        quiz_f.fract() == 0.0,
        "expected integer quiz score, got {quiz_val}"
    );
    let initial_percent = round2((quiz_f * 40.0 + 90.0 * 35.0) / 75.0 + 5.0);
    assert_eq!(
        json_as_f64(&proposed["preview"]["percent"]),
        Some(initial_percent)
    );
    assert_eq!(proposed["preview"]["passed"], initial_percent >= 47.0);
    assert_eq!(find_comp(&proposed, "exam")["status"], "excused");

    let reviewed = json!({
        "user_id": f.learner,
        "expected_review": 0,
        "expected_release": 0,
        "fingerprint": proposed["fingerprint"],
        "reason": "",
    });
    let mut bad_fp_review = reviewed.clone();
    bad_fp_review["fingerprint"] = json!("0".repeat(64));
    assert_rejects(
        change_weighted(&f.teacher, "review", 1, bad_fp_review).await,
        "PT409",
    );
    assert_eq!(
        change_weighted(&f.teacher, "review", 1, reviewed.clone()).await?,
        json!({"version": 1})
    );

    let release = json!({"user_id": f.learner, "expected_review": 1, "expected_release": 0});
    assert_eq!(
        read_weighted(&f.learner, None, None).await?["history"],
        json!([])
    );
    assert_eq!(
        read_weighted(&f.learner, None, None).await?["review"],
        Value::Null
    );
    assert_rejects(
        change_weighted(&f.teacher, "release", 1, release.clone()).await,
        "42501",
    );

    f.sql(&format!(
        "insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)\n          values ({},3,'released','[8]','','private correction')",
        q(&main_attempt)
    ))
    .await?;
    assert_rejects(
        change_weighted(&f.admin, "release", 1, release.clone()).await,
        "PT409",
    );
    let corrected = read_weighted(&f.teacher, Some(&f.learner), None).await?;
    let corrected_percent = round2((quiz_f * 40.0 + 80.0 * 35.0) / 75.0 + 5.0);
    assert_eq!(
        json_as_f64(&corrected["preview"]["percent"]),
        Some(corrected_percent)
    );
    let mut re_review = reviewed.clone();
    re_review["expected_review"] = json!(1);
    re_review["fingerprint"] = corrected["fingerprint"].clone();
    change_weighted(&f.teacher, "review", 1, re_review).await?;

    let mut rel2 = release.clone();
    rel2["expected_review"] = json!(2);
    let (pub_a, pub_b) = tokio::join!(
        change_weighted(&f.admin, "release", 1, rel2.clone()),
        change_weighted(&f.admin, "release", 1, rel2),
    );
    let (pub_ok, pub_err) = match (pub_a, pub_b) {
        (Ok(v), Err(e)) | (Err(e), Ok(v)) => (v, e),
        (Ok(_), Ok(_)) => return Err(QaError::new("expected one concurrent release to fail")),
        (Err(e1), Err(e2)) => return Err(QaError::new(format!("both failed: {e1}; {e2}"))),
    };
    assert_eq!(pub_ok, json!({"version": 1}));
    assert!(pub_err.matches("PT409"), "expected PT409, got {pub_err}");

    let first_release = read_weighted(&f.learner, None, None).await?["history"][0].clone();
    assert_eq!(
        first_release["result"]["percent"],
        corrected["preview"]["percent"]
    );
    assert_eq!(first_release["reason"], Value::Null);
    assert!(
        !first_release["result"]
            .as_object()
            .expect("result")
            .contains_key("basis")
    );
    assert_eq!(
        read_weighted(&f.second, None, None).await?["history"],
        json!([])
    );

    let mut zero_policy = policy.clone();
    zero_policy["missing_required"] = json!("zero");
    zero_policy["separate_reviewer"] = json!(false);
    assert_eq!(
        change_weighted(&f.teacher, "policy", 1, zero_policy).await?,
        json!({"version": 2})
    );
    let zero_preview = read_weighted(&f.teacher, Some(&f.learner), None).await?["preview"].clone();
    assert_eq!(
        zero_preview["components"]
            .as_array()
            .expect("components")
            .iter()
            .find(|c| c["key"] == "exam")
            .expect("exam")["status"],
        "zero"
    );
    let zero_percent = round2((quiz_f * 40.0 + 80.0 * 35.0) / 100.0 + 5.0);
    assert_eq!(json_as_f64(&zero_preview["percent"]), Some(zero_percent));

    f.sql(&format!(
        "update private.course_timed_exams set version=2,published_at=clock_timestamp() where run_id={}",
        q(&f.run)
    ))
    .await?;
    let exam_preview = read_weighted(&f.teacher, Some(&f.learner), None).await?;
    let second_percent = round2((quiz_f * 40.0 + 80.0 * 35.0 + 80.0 * 25.0) / 100.0 + 5.0);
    assert_eq!(
        json_as_f64(&exam_preview["preview"]["percent"]),
        Some(second_percent)
    );
    assert_eq!(
        json_as_f64(&find_comp(&exam_preview, "exam")["score"]),
        Some(80.0)
    );
    assert_eq!(
        read_weighted(&f.learner, None, None).await?["history"],
        json!([first_release])
    );

    let replacement = json!({
        "user_id": f.learner,
        "expected_review": 2,
        "expected_release": 1,
        "fingerprint": exam_preview["fingerprint"],
        "reason": "",
    });
    assert_rejects(
        change_weighted(&f.teacher, "review", 2, replacement.clone()).await,
        "22023",
    );
    let mut reason_replacement = replacement;
    reason_replacement["reason"] = json!("Fictional numeric exam released");
    change_weighted(&f.teacher, "review", 2, reason_replacement).await?;
    change_weighted(
        &f.teacher,
        "release",
        2,
        json!({"user_id": f.learner, "expected_review": 3, "expected_release": 1}),
    )
    .await?;
    let official = read_weighted(&f.learner, None, None).await?["history"].clone();
    assert_eq!(
        json_as_f64(&official[0]["result"]["percent"]),
        Some(second_percent)
    );
    assert_eq!(official[0]["reason"], Value::Null);
    assert_eq!(
        read_weighted(&f.learner, None, Some(2)).await?["history"],
        json!([first_release])
    );
    assert_eq!(
        read_weighted(&f.teacher, Some(&f.learner), None).await?["history"][0]["reason"],
        "Fictional numeric exam released"
    );

    let xapi = || async {
        let now = now_ms();
        let val = f
            .rpc(
                &f.admin,
                "course_xapi_statements",
                &[
                    q(&f.run),
                    q(&format_utc_millis(now - 86_400_000)?),
                    q(&format_utc_millis(now + 86_400_000)?),
                ],
            )
            .await?;
        assert_xapi_archive(&val)?;
        Ok::<Value, QaError>(val)
    };
    let archive = xapi().await?;
    let scored: Vec<&Value> = archive["statements"]
        .as_array()
        .expect("statements")
        .iter()
        .filter(|entry| {
            entry["verb"]["id"]
                .as_str()
                .is_some_and(|s| s.ends_with("/scored"))
        })
        .collect();
    let scored_raws: Vec<Option<f64>> = scored
        .iter()
        .map(|entry| json_as_f64(&entry["result"]["score"]["raw"]))
        .collect();
    assert_eq!(
        scored_raws,
        vec![
            json_as_f64(&first_release["result"]["percent"]),
            Some(second_percent),
        ]
    );
    assert!(scored.iter().all(|entry| {
        entry["object"]["id"]
            .as_str()
            .is_some_and(|s| s.ends_with("/weighted-grade"))
    }));
    let scored_str = serde_json::to_string(&scored)?;
    assert!(!scored_str.contains("Fictional numeric exam released"));
    assert_eq!(xapi().await?, archive);

    let optional_items: Vec<Value> = items
        .iter()
        .map(|item| {
            if item["key"] == "exam" {
                let mut cloned = item.clone();
                cloned["treatment"] = json!("optional");
                cloned
            } else {
                item.clone()
            }
        })
        .collect();
    f.sql(&format!(
        "update private.course_timed_exams set published_at=null where run_id={}",
        q(&f.run)
    ))
    .await?;
    let mut optional_policy = policy;
    optional_policy["items"] = Value::Array(optional_items);
    change_weighted(&f.admin, "policy", 2, optional_policy).await?;
    let optional = read_weighted(&f.teacher, Some(&f.learner), None).await?["preview"].clone();
    assert_eq!(optional["percent"], corrected["preview"]["percent"]);
    assert_eq!(
        optional["components"]
            .as_array()
            .expect("components")
            .iter()
            .find(|c| c["key"] == "exam")
            .expect("exam")["status"],
        "missing"
    );
    Ok(())
}

async fn check_revocation_removal(f: &Fixture) -> Result<(), QaError> {
    f.sql(&format!(
        "update public.client_organisation_memberships set removed_at=now() where user_id={};update public.course_enrolments set status='removed' where user_id={};",
        q(&f.client),
        q(&f.learner),
    ))
    .await?;
    assert_rejects(f.workspace(&f.client, &f.run).await, "42501");
    assert_rejects(f.workspace(&f.learner, &f.run).await, "42501");
    assert_rejects(f.browser_workspace(&f.client, &f.run).await, "42501");
    assert_rejects(f.browser_workspace(&f.learner, &f.run).await, "42501");
    assert_rejects(f.navigation(&f.client, &f.run).await, "42501");
    assert_rejects(f.navigation(&f.learner, &f.run).await, "42501");
    assert_rejects(f.gradebook(&f.learner, &f.run, 0, 20).await, "42501");

    f.sql(&format!(
        "update public.profiles set active=false where id={}",
        q(&f.teacher)
    ))
    .await?;
    assert_rejects(f.workspace(&f.teacher, &f.run).await, "42501");
    assert_rejects(f.browser_workspace(&f.teacher, &f.run).await, "42501");
    assert_rejects(f.navigation(&f.teacher, &f.run).await, "42501");
    assert_rejects(f.gradebook(&f.teacher, &f.run, 0, 20).await, "42501");
    Ok(())
}

async fn check_attendance_followup_pagination(f: &Fixture) -> Result<(), QaError> {
    let course = random_uuid();
    let lesson = random_uuid();
    let participant_ids: Vec<String> = (1..=51)
        .map(|n| format!("00000000-0000-4000-8000-{n:012}"))
        .collect();
    let user_values = participant_ids
        .iter()
        .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
        .collect::<Vec<_>>()
        .join(",");
    let enrolment_values = participant_ids
        .iter()
        .map(|id| format!("({},{},'enrolled',{})", q(&course), q(id), q(&f.admin)))
        .collect::<Vec<_>>()
        .join(",");
    let attendance_values = participant_ids[..50]
        .iter()
        .map(|id| format!("({},{},'attended','present')", q(&lesson), q(id)))
        .collect::<Vec<_>>()
        .join(",");

    f.sql(&format!(
        "insert into public.course_runs(id,template_id,organisation_id)\n              values ({},{},{});\n          insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n              values ({},{},now()-interval '2 hours',now()-interval '1 hour');\n          insert into auth.users(id,email)\n              values {user_values};\n          insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n              values {enrolment_values};\n          insert into private.course_attendance(session_id,user_id,state,register_status)\n              values {attendance_values};",
        q(&course),
        q(&f.template),
        q(&f.org),
        q(&lesson),
        q(&course),
    ))
    .await?;

    let unfiltered = f.rpc(&f.admin, "course_statistics", &[q(&course)]).await?;
    assert_eq!(
        unfiltered["participants"]
            .as_array()
            .expect("participants")
            .len(),
        50
    );
    assert_eq!(unfiltered["next_after"], participant_ids[49]);
    let open = f
        .rpc(
            &f.admin,
            "course_statistics_with_attendance_filter",
            &[q(&course), q("unmarked")],
        )
        .await?;
    let open_ids: Vec<String> = open["participants"]
        .as_array()
        .expect("participants")
        .iter()
        .map(|p| p["user_id"].as_str().expect("user_id").to_owned())
        .collect();
    assert_eq!(open_ids, vec![participant_ids[50].clone()]);
    assert_eq!(open["next_after"], Value::Null);
    assert_eq!(open["totals"], unfiltered["totals"]);
    Ok(())
}

async fn check_catalogue_pagination_and_search(f: &Fixture) -> Result<(), QaError> {
    let customer = random_uuid();
    let outside = random_uuid();
    let contact = random_uuid();
    let ordinary = random_uuid();
    let named = random_uuid();
    let private_template = random_uuid();
    let ids: Vec<String> = (1..=211)
        .map(|n| format!("a1000000-0000-4000-8000-{n:012}"))
        .collect();
    let foreign_id = random_uuid();

    let run_values = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let tpl = if i == ids.len() - 1 {
                &named
            } else {
                &ordinary
            };
            format!("({},{},{})", q(id), q(tpl), q(&customer))
        })
        .collect::<Vec<_>>()
        .join(",");
    let session_run_ids = ids[..120]
        .iter()
        .map(|id| q(id))
        .collect::<Vec<_>>()
        .join(",");

    f.sql(&format!(
        "insert into auth.users(id,email) values ({},{});\n          insert into public.user_roles(user_id,role) values ({},'client');\n          insert into public.organisations(id,name) values ({},'Fictional Catalog Customer'),({},'Foreign Catalog Customer');\n          insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});\n          insert into public.course_templates(id,title,description,syllabus) values\n            ({},'Capital Class','Full course description','Full syllabus'),\n            ({},'Rare %_ class','Full course description','Full syllabus'),\n            ({},'Rare %_ foreign','Private description','Private syllabus');\n          insert into public.course_runs(id,template_id,organisation_id) values\n            {run_values},\n            ({},{},{});\n          insert into public.course_sessions(course_run_id,starts_at,ends_at)\n            select id,'2041-03-04 10:11:12.123456+00','2041-03-04 11:30:00+00'\n            from public.course_runs where id in ({session_run_ids});",
        q(&contact),
        q(&format!("{contact}@example.invalid")),
        q(&contact),
        q(&customer),
        q(&outside),
        q(&contact),
        q(&customer),
        q(&ordinary),
        q(&named),
        q(&private_template),
        q(&foreign_id),
        q(&private_template),
        q(&outside),
    ))
    .await?;

    f.rpc(
        &f.admin,
        "set_company_premium",
        &[
            q(&customer),
            "true".to_owned(),
            "0".to_owned(),
            q(&random_uuid()),
        ],
    )
    .await?;

    let page = |who: &str, cursor: Option<&Value>, search: Option<&str>| {
        let who = who.to_owned();
        let at_arg = cursor
            .and_then(|c| c.get("at"))
            .and_then(Value::as_str)
            .map(q)
            .unwrap_or_else(|| "null".to_owned());
        let id_arg = cursor
            .and_then(|c| c.get("id"))
            .and_then(Value::as_str)
            .map(q)
            .unwrap_or_else(|| "null".to_owned());
        let search_arg = search.map(q).unwrap_or_else(|| "null".to_owned());
        async move {
            f.rpc(&who, "my_course_workspaces", &[at_arg, id_arg, search_arg])
                .await
        }
    };

    let legacy = f.rpc(&contact, "my_course_workspaces", &[]).await?;
    let legacy_arr = legacy.as_array().expect("legacy array");
    assert_eq!(legacy_arr.len(), 200);
    assert_eq!(legacy_arr[0]["syllabus"], "Full syllabus");

    let mut items: Vec<Value> = Vec::new();
    let mut cursor: Option<Value> = None;
    let mut saw_exact_time = false;
    let mut saw_null_time = false;
    loop {
        let loaded = page(&contact, cursor.as_ref(), None).await?;
        let loaded_items = loaded["items"].as_array().expect("items array");
        items.extend(loaded_items.iter().cloned());
        cursor = if loaded["next_cursor"].is_null() {
            None
        } else {
            Some(loaded["next_cursor"].clone())
        };
        if let Some(ref cur) = cursor {
            assert_eq!(
                cur["id"],
                loaded_items.last().expect("non-empty page")["id"]
            );
            assert!(items.len() <= 200);
            if cur["at"].is_null() {
                saw_null_time = true;
            } else if cur["at"].as_str().is_some_and(|s| s.contains(".123456")) {
                saw_exact_time = true;
            }
        } else {
            break;
        }
    }
    assert!(saw_exact_time);
    assert!(saw_null_time);
    let item_ids: Vec<String> = items
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_owned())
        .collect();
    assert_eq!(item_ids, ids);

    let detail_fields = [
        "description",
        "syllabus",
        "venue",
        "delivery_type",
        "participant",
        "next_start_at",
    ];
    let stripped_legacy: Vec<Value> = legacy_arr
        .iter()
        .map(|item| {
            let obj = item.as_object().expect("legacy item object");
            let filtered: Map<String, Value> = obj
                .iter()
                .filter(|(k, _)| !detail_fields.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            Value::Object(filtered)
        })
        .collect();
    assert_eq!(items[..200], stripped_legacy[..]);

    let search_customer_ids: Vec<String> = page(&contact, None, Some("Fictional Catalog Customer"))
        .await?["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_owned())
        .collect();
    assert_eq!(search_customer_ids, ids[..40]);

    let search_rare_ids: Vec<String> = page(&contact, None, Some("RARE %_")).await?["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_owned())
        .collect();
    assert_eq!(search_rare_ids, vec![ids.last().expect("last id").clone()]);

    assert_eq!(
        page(&contact, None, Some("Foreign Catalog Customer")).await?["items"],
        json!([])
    );
    let bad_cursor = json!({"at": "2041-03-04T10:11:12Z", "id": null});
    assert_rejects(page(&contact, Some(&bad_cursor), None).await, "22023");
    Ok(())
}
