//! Confirm the licensed exam decision while both editions keep retained PDFs private.
//!
//! Ported from `scripts/academy-exam-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

const ENDPOINT: &str = "set_course_exam_required";

fn gate(name: &str, method: &str) -> String {
    format!(
        "set local request.path={};set local request.method={};select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(method),
    )
}

fn date_offset(now: i64, days: i64) -> Result<String, QaError> {
    format_utc_millis(now + days * 86_400_000)
}

fn validate_academy_rpc_response(name: &str, value: Value) -> Result<Value, QaError> {
    ContractValidator::academy().validate_rpc_response(name, 200, &value)?;
    Ok(value)
}

fn assert_rejects_match<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got {err}"
    );
}

fn projection(required: bool, version: Option<i64>, can_edit: bool) -> Value {
    json!({
        "required": required,
        "version": version,
        "can_edit": can_edit,
        "documents": [],
    })
}

async fn run_academy_exam_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_exam_requirement", move |db| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let client = random_uuid();
        let stranger = random_uuid();
        let learner = random_uuid();
        let outside = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let other_run = random_uuid();
        let consent = random_uuid();
        let document = random_uuid();
        let answer = random_uuid();
        let paper = random_uuid();
        let answer_share = random_uuid();
        let paper_share = random_uuid();

        let key = AcademyKeyPair::generate()?;
        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: "ab".repeat(20),
            issued_at: date_offset(now, -8)?,
            starts_at: date_offset(now, -5)?,
            expires_at: date_offset(now, 20)?,
            grace_until: date_offset(now, 25)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 15,
                storage_bytes: 1_000_000,
                api_requests_per_minute: 60,
            },
        };

        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: sign_academy_licence(&terms, &key.signing_key)?,
                public_key: key.verifying_key,
                expected: AcademyExpected::from(&terms),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;

        let users = [
            (&manager, "admin"),
            (&teacher, "lecturer"),
            (&client, "client"),
            (&stranger, "client"),
            (&learner, "participant"),
            (&outside, "lecturer"),
        ];
        let users_values = users
            .iter()
            .map(|(id, _)| format!("({}, {},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = users
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values\n      {users_values};\n      insert into public.user_roles(user_id,role) values\n      {roles_values};\n      insert into public.organisations(id,name) values\n        ({},'Fictional Academy'),({},'Fictional Other Academy');\n      insert into public.client_organisation_memberships(user_id,organisation_id)\n        values({},{}),({},{});\n      insert into public.course_templates(id,title) values({},'Fictional exam course');\n      insert into public.course_runs(id,template_id,organisation_id) values\n        ({},{},{}),({},{},{});\n      insert into public.course_sessions(course_run_id,starts_at,ends_at) values\n        ({},now()+interval '1 day',now()+interval '25 hours');\n      insert into private.company_participant_link_requests\n        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)\n        select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '2 days'\n        from public.profiles where id={};\n      insert into private.company_participant_memberships\n        (organisation_id,user_id,status,link_request_id,invited_by,joined_at)\n        values({},{},'active',{},{},now());\n      insert into public.course_enrolments(course_run_id,user_id,enrolled_by,status)\n        values({},{},{},'enrolled');\n      insert into public.documents (id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n        values({},{},{},'personal','material','fixture.pdf','application/pdf',24,'clean',{});\n      insert into public.document_versions\n        (id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n        values ({},{},{},{},1,'fictional/answer.pdf','fictional answer key.pdf','application/pdf',24,'clean',{}),\n          ({},{},{},{},2,'fictional/paper.pdf','fictional student paper.pdf','application/pdf',24,'clean',{});\n      insert into private.course_exam_documents(id,run_id,version_id,audience,created_by)\n        values({},{},{},'exam_staff',{}),\n          ({},{},{},'students',{});",
            q(&org),
            q(&other_org),
            q(&client),
            q(&org),
            q(&stranger),
            q(&other_org),
            q(&template),
            q(&run),
            q(&template),
            q(&org),
            q(&other_run),
            q(&template),
            q(&other_org),
            q(&run),
            q(&consent),
            q(&org),
            q(&manager),
            q(&random_uuid()),
            q(&learner),
            q(&org),
            q(&learner),
            q(&consent),
            q(&manager),
            q(&run),
            q(&learner),
            q(&manager),
            q(&document),
            q(&teacher),
            q(&teacher),
            q(&random_uuid()),
            q(&answer),
            q(&document),
            q(&teacher),
            q(&random_uuid()),
            q(&"a".repeat(64)),
            q(&paper),
            q(&document),
            q(&teacher),
            q(&random_uuid()),
            q(&"b".repeat(64)),
            q(&answer_share),
            q(&run),
            q(&answer),
            q(&teacher),
            q(&paper_share),
            q(&run),
            q(&paper),
            q(&teacher),
        ))
        .await?;

        let workspace = |who: &str, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            async move {
                let value = db
                    .actor_json(
                        &who,
                        &format!(
                            "{}select public.course_workspace({})",
                            gate("course_workspace", "GET"),
                            q(&course)
                        ),
                    )
                    .await?;
                validate_academy_rpc_response("course_workspace", value)
            }
        };

        let write_sql = |required: bool, previous: i64, course: &str| {
            format!(
                "select public.set_course_exam_required({},{required},{previous})",
                q(course)
            )
        };

        let set = |who: &str, required: bool, previous: i64, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("{}{}", gate(ENDPOINT, "POST"), write_sql(required, previous, course));
            async move {
                let value = db.actor_json(&who, &stmt).await?;
                validate_academy_rpc_response(ENDPOINT, value)
            }
        };

        let set_profile = |enabled: bool, release: &str| {
            let db = db.clone();
            let stmt = format!(
                "select private.configure_academy_course_access({},{},{enabled})",
                q(&installation),
                q(release),
            );
            async move { db.sql(&stmt).await }
        };

        let renew = |db: &std::sync::Arc<TestDatabase>,
                     release_commit: Option<&str>,
                     issued_at: Option<String>,
                     expires_at: Option<String>,
                     grace_until: Option<String>| {
            let mut next = terms.clone();
            if let Some(rc) = release_commit {
                next.release_commit = rc.to_owned();
            }
            if let Some(ia) = issued_at {
                next.issued_at = ia;
            }
            if let Some(ea) = expires_at {
                next.expires_at = ea;
            }
            if let Some(gu) = grace_until {
                next.grace_until = gu;
            }
            let db = std::sync::Arc::clone(db);
            async move {
                let json_str = serde_json::to_string(&next)?;
                db.sql(&format!(
                    "select private.apply_verified_installation_licence({}::jsonb)",
                    q(&json_str)
                ))
                .await
            }
        };

        assert_rejects_match(workspace(&manager, &run).await, "42501");
        assert_rejects_match(
            db.actor(&manager, &write_sql(true, 0, &run)).await,
            "42501",
        );

        set_profile(true, &terms.release_commit).await?;
        for who in [&teacher, &learner, &stranger, &outside] {
            assert_rejects_match(set(who, true, 0, &run).await, "42501");
        }
        assert_eq!(
            workspace(&client, &run).await?["exams"],
            projection(false, Some(0), true)
        );
        assert_eq!(
            workspace(&learner, &run).await?["exams"],
            projection(false, None, false)
        );

        let assigned = db
            .actor_json(
                &manager,
                &format!(
                    "{}select public.academy_assign_course_instructor({},{},{})",
                    gate("academy_assign_course_instructor", "POST"),
                    q(&run),
                    q(&teacher),
                    q(&random_uuid())
                ),
            )
            .await?;
        assert_eq!(assigned["status"], "confirmed");
        assert_eq!(
            workspace(&teacher, &run).await?["exams"],
            projection(false, Some(0), true)
        );

        for method in ["GET", "HEAD", "PATCH"] {
            assert_rejects_match(db.actor(&teacher, &gate(ENDPOINT, method)).await, "42501");
        }
        assert_rejects_match(
            db.sql(&format!("set role service_role;{}", gate(ENDPOINT, "POST")))
                .await,
            "42501",
        );
        assert_rejects_match(set(&client, true, 0, &other_run).await, "42501");

        assert_eq!(
            set(&teacher, true, 0, &run).await?,
            json!({ "required": true, "version": 1 })
        );
        assert_eq!(
            workspace(&learner, &run).await?["exams"],
            projection(true, None, false)
        );
        let learner_ws_json = serde_json::to_string(&workspace(&learner, &run).await?)?;
        assert!(
            !learner_ws_json.contains("fictional answer key")
                && !learner_ws_json.contains("fictional student paper"),
            "unexpected private exam document in learner workspace: {learner_ws_json}"
        );
        assert_eq!(
            workspace(&manager, &run).await?["exams"],
            projection(true, Some(1), true)
        );

        for who in [&learner, &teacher, &manager, &client] {
            for selected in [&answer_share, &paper_share] {
                assert_rejects_match(
                    db.actor(
                        who,
                        &format!(
                            "{}select public.course_document_access('exam',{})",
                            gate("course_document_access", "POST"),
                            q(selected)
                        ),
                    )
                    .await,
                    "42501",
                );
                assert_rejects_match(
                    db.actor(
                        who,
                        &format!(
                            "{}select public.course_document_access('resource',{})",
                            gate("course_document_access", "POST"),
                            q(selected)
                        ),
                    )
                    .await,
                    "42501",
                );
            }
        }

        assert_rejects_match(
            db.actor(&teacher, &gate("course_workspace_action", "POST"))
                .await,
            "42501",
        );
        db.actor(&teacher, &gate("remove_course_exam_pdf", "POST"))
            .await?;
        assert_rejects_match(
            db.actor(
                &learner,
                &format!(
                    "{}select public.remove_course_exam_pdf({},{})",
                    gate("remove_course_exam_pdf", "POST"),
                    q(&run),
                    q(&answer_share)
                ),
            )
            .await,
            "42501",
        );

        let (attempt_teacher, attempt_client) = tokio::join!(
            set(&teacher, false, 1, &run),
            set(&client, true, 1, &run),
        );
        let results = [attempt_teacher, attempt_client];
        let ok_count = results.iter().filter(|r| r.is_ok()).count();
        assert_eq!(ok_count, 1, "expected exactly 1 fulfilled concurrent write");
        let rejected_err = results
            .into_iter()
            .find_map(Result::err)
            .expect("expected 1 rejected concurrent write");
        assert!(
            rejected_err.matches("PT409"),
            "expected PT409, got {rejected_err}"
        );

        assert_eq!(
            set(&client, false, 2, &run).await?,
            json!({ "required": false, "version": 3 })
        );
        assert_eq!(
            workspace(&learner, &run).await?["exams"],
            projection(false, None, false)
        );
        assert_eq!(
            set(&teacher, true, 3, &run).await?,
            json!({ "required": true, "version": 4 })
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.course_enrolments where course_run_id={} and user_id={}",
                q(&run),
                q(&learner)
            ))
            .await?,
            "enrolled"
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
            q(&client),
            q(&org)
        ))
        .await?;
        assert_rejects_match(set(&client, false, 4, &run).await, "42501");

        let claim_id = assigned["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing assigned.claim_id"))?;
        db.actor(
            &manager,
            &format!(
                "{}select public.academy_release_course_instructor({},{},'Fictional teaching change',{})",
                gate("academy_release_course_instructor", "POST"),
                q(&run),
                q(claim_id),
                q(&random_uuid())
            ),
        )
        .await?;
        assert_rejects_match(set(&teacher, false, 4, &run).await, "42501");

        let next_release = "cd".repeat(20);
        renew(&db, Some(&next_release), Some(date_offset(now, -7)?), None, None).await?;
        assert_rejects_match(workspace(&manager, &run).await, "42501");
        set_profile(true, &next_release).await?;
        renew(
            &db,
            Some(&next_release),
            Some(date_offset(now, -6)?),
            Some(date_offset(now, -2)?),
            None,
        )
        .await?;
        assert_eq!(
            workspace(&manager, &run).await?["exams"],
            projection(true, Some(4), false)
        );
        assert_eq!(
            workspace(&learner, &run).await?["exams"],
            projection(true, None, false)
        );
        assert_rejects_match(set(&manager, false, 4, &run).await, "42501");
        assert_rejects_match(
            db.actor(&manager, &write_sql(false, 4, &run)).await,
            "42501",
        );

        renew(
            &db,
            Some(&next_release),
            Some(date_offset(now, -5)?),
            Some(date_offset(now, -2)?),
            Some(date_offset(now, -1)?),
        )
        .await?;
        assert_rejects_match(workspace(&learner, &run).await, "42501");
        assert_rejects_match(set(&manager, false, 4, &run).await, "42501");

        assert_eq!(
            db.sql(&format!(
                "select required::text || ':' || version from private.course_exam_settings where run_id={}",
                q(&run)
            ))
            .await?,
            "true:4"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_exam_documents where run_id={} and removed_at is null",
                q(&run)
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where resource_id={} and action='course.exam_requirement_changed'",
                q(&run)
            ))
            .await?,
            "4"
        );

        println!(
            "PASS {edition} versioned exam requirement, learner status, retained answers, role revocation and grace"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_exam_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_exam_self_hosted") {
        return;
    }
    run_academy_exam_edition("customer-self-hosted")
        .await
        .expect("db_academy_exam_self_hosted failed");
}

#[tokio::test]
async fn db_academy_exam_managed() {
    if !qa::require_portal_test_mode("db_academy_exam_managed") {
        return;
    }
    run_academy_exam_edition("customer-managed")
        .await
        .expect("db_academy_exam_managed failed");
}
