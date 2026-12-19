//! Ported from `scripts/academy-composable-roles-db-tests.mjs`.
//! Actual PostgreSQL role-editor and current resource gates for both dedicated editions.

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
use serde_json::{Value, json};
use std::sync::Arc;

enum RpcArg<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Str(&'a str),
}

impl RpcArg<'_> {
    fn to_sql(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Str(s) => q(s),
        }
    }
}

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[RpcArg<'_>],
) -> Result<Value, QaError> {
    let args_sql = args
        .iter()
        .map(RpcArg::to_sql)
        .collect::<Vec<_>>()
        .join(",");
    let stmt = format!(
        "
      set local request.path={path}; set local request.method='POST';
      select public.require_portal_access();
      select to_jsonb(public.{name}({args_sql}));",
        path = q(&format!("/rpc/{name}")),
    );
    let raw = db.actor(who, &stmt).await?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(trimmed)?)
    }
}

async fn run_academy_composable_roles_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_composable_roles", move |db: Arc<TestDatabase>| async move {
        let edition = edition_owned.as_str();
        let admin = random_uuid();
        let manager = random_uuid();
        let combined = random_uuid();
        let course_template = random_uuid();
        let learning_org = random_uuid();
        let company_org = random_uuid();
        let teaching_org = random_uuid();
        let learning_course = random_uuid();
        let company_course = random_uuid();
        let teaching_course = random_uuid();

        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: random_uuid(),
            edition: edition.to_owned(),
            release_commit: "ab".repeat(20),
            issued_at: date_offset(now, -2.0)?,
            starts_at: date_offset(now, -1.0)?,
            expires_at: date_offset(now, 10.0)?,
            grace_until: date_offset(now, 15.0)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 3,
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

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at) values
        ({admin_q},'admin@example.invalid',now()),({manager_q},'manager@example.invalid',now()),
        ({combined_q},'local-member@example.invalid',now());
      insert into public.user_roles(user_id,role) values
        ({admin_q},'admin'),({manager_q},'management'),({combined_q},'client');
      insert into public.organisations(id,name) values ({learning_org_q},'Fictional Learning'),
        ({company_org_q},'Fictional Company'),({teaching_org_q},'Fictional Teaching');
      insert into public.client_organisation_memberships(user_id, organisation_id) values ({combined_q},{company_org_q});
      insert into public.course_templates(id,title) values ({template_q},'Fictional Workshop');
      insert into public.course_runs(id,template_id,organisation_id) values
        ({learning_course_q},{template_q},{learning_org_q}),
        ({company_course_q},{template_q},{company_org_q}),
        ({teaching_course_q},{template_q},{teaching_org_q});
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
        ({learning_course_q},now()+interval '1 day',now()+interval '25 hours'),
        ({company_course_q},now()+interval '2 days',now()+interval '49 hours'),
        ({teaching_course_q},now()+interval '3 days',now()+interval '73 hours');",
            admin_q = q(&admin),
            manager_q = q(&manager),
            combined_q = q(&combined),
            learning_org_q = q(&learning_org),
            company_org_q = q(&company_org),
            teaching_org_q = q(&teaching_org),
            template_q = q(&course_template),
            learning_course_q = q(&learning_course),
            company_course_q = q(&company_course),
            teaching_course_q = q(&teaching_course),
        ))
        .await?;

        let academy = ContractValidator::academy();
        let read = |target: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let target = target.to_owned();
            async move {
                let val = rpc(&db, &admin, "academy_member_roles", &[RpcArg::Str(&target)]).await?;
                academy.validate_rpc_response("academy_member_roles", 200, &val)?;
                Ok::<Value, QaError>(val)
            }
        };
        let change = |role: &str, scope: Option<&str>, enabled: bool, revision: &str, target: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let role = role.to_owned();
            let scope = scope.map(str::to_owned);
            let revision = revision.to_owned();
            let target = target.to_owned();
            async move {
                let scope_arg = match scope.as_deref() {
                    Some(s) => RpcArg::Str(s),
                    None => RpcArg::Null,
                };
                let val = rpc(
                    &db,
                    &admin,
                    "academy_set_member_role",
                    &[
                        RpcArg::Str(&target),
                        RpcArg::Str(&role),
                        scope_arg,
                        RpcArg::Bool(enabled),
                        RpcArg::Str(&revision),
                    ],
                )
                .await?;
                academy.validate_rpc_response("academy_set_member_role", 200, &val)?;
                Ok::<Value, QaError>(val)
            }
        };
        let assign = |who: &str, target: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let teaching_course = teaching_course.clone();
            let target = target.to_owned();
            async move {
                let key_id = random_uuid();
                rpc(
                    &db,
                    &who,
                    "academy_assign_course_instructor",
                    &[
                        RpcArg::Str(&teaching_course),
                        RpcArg::Str(&target),
                        RpcArg::Str(&key_id),
                    ],
                )
                .await
            }
        };
        let workspace = |who: &str, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            async move { rpc(&db, &who, "course_workspace", &[RpcArg::Str(&course)]).await }
        };

        let initial = read(&combined).await?;
        let initial_rev = initial["revision"].as_str().expect("initial revision");
        assert_eq!(
            initial["roles"],
            json!([{
                "role": "client",
                "organisation_id": company_org,
                "organisation_name": "Fictional Company",
            }])
        );
        assert_eq!(
            workspace(&combined, &company_course).await?["access"]["client"],
            true
        );
        let err = workspace(&combined, &learning_course)
            .await
            .expect_err("learning course workspace must fail");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(assign(&manager, &manager).await?["status"], "not_eligible");
        assert_eq!(assign(&admin, &combined).await?["status"], "not_eligible");
        let err = assign(&combined, &combined)
            .await
            .expect_err("self-assign by non-admin must fail");
        assert!(err.matches("42501"), "{err}");

        for caller in [&combined, &manager] {
            let err = rpc(
                &db,
                caller,
                "academy_member_roles",
                &[RpcArg::Str(&combined)],
            )
            .await
            .expect_err("non-admin academy_member_roles must fail");
            assert!(err.matches("42501"), "{err}");

            let err = rpc(
                &db,
                caller,
                "academy_set_member_role",
                &[
                    RpcArg::Str(&combined),
                    RpcArg::Str("lecturer"),
                    RpcArg::Null,
                    RpcArg::Bool(true),
                    RpcArg::Str(initial_rev),
                ],
            )
            .await
            .expect_err("non-admin academy_set_member_role must fail");
            assert!(err.matches("42501"), "{err}");
        }

        let err = rpc(&db, &admin, "academy_member_roles", &[RpcArg::Str(&admin)])
            .await
            .expect_err("admin inspecting own roles must fail");
        assert!(err.matches("42501"), "{err}");

        let err = change("admin", None, true, initial_rev, &combined)
            .await
            .expect_err("granting admin role via member editor must fail");
        assert!(err.matches("22023"), "{err}");

        let err = change("client", Some(&company_org), false, initial_rev, &combined)
            .await
            .expect_err("removing last role must fail with PT409");
        assert!(err.matches("PT409"), "{err}");

        // Three explicitly different scopes remain independent on the same seat.
        let company_teacher = change("lecturer", None, true, initial_rev, &combined).await?;
        let company_teacher_rev = company_teacher["revision"]
            .as_str()
            .expect("company_teacher revision");

        let err = change("participant", Some(&learning_org), true, initial_rev, &combined)
            .await
            .expect_err("stale revision must fail with PT409");
        assert!(err.matches("PT409"), "{err}");

        let all = change(
            "participant",
            Some(&learning_org),
            true,
            company_teacher_rev,
            &combined,
        )
        .await?;
        let all_rev = all["revision"].as_str().expect("all revision");
        assert_eq!(all["roles"].as_array().expect("roles array").len(), 3);
        assert_eq!(
            db.sql("select occupied from private.academy_seat_usage()")
                .await?,
            "3"
        );

        let confirmed = assign(&admin, &combined).await?;
        assert_eq!(confirmed["status"], "confirmed");
        assert_eq!(
            workspace(&combined, &teaching_course).await?["access"]["teacher"],
            true
        );

        // Academy direct scheduling is authorized by its licence and current
        // instructor assignment even when the marketplace uses management-only disclosure.
        db.sql("update private.assignment_customer_policy set mode='management_only'")
            .await?;
        let meeting_url = "https://academy.example.invalid/workshop";
        assert_eq!(
            rpc(
                &db,
                &combined,
                "set_course_meeting_link",
                &[
                    RpcArg::Str(&teaching_course),
                    RpcArg::Str(meeting_url),
                    RpcArg::Int(0),
                ],
            )
            .await?["url"],
            meeting_url
        );
        assert_eq!(
            workspace(&combined, &teaching_course).await?["meeting_link"]["url"],
            meeting_url
        );
        assert_eq!(
            workspace(&combined, &company_course).await?["access"]["client"],
            true
        );
        let err = workspace(&combined, &learning_course)
            .await
            .expect_err("learning course before enrolment must fail");
        assert!(err.matches("42501"), "{err}");

        rpc(
            &db,
            &admin,
            "manage_course_enrolment",
            &[
                RpcArg::Str(&learning_course),
                RpcArg::Str(&combined),
                RpcArg::Str("enrolled"),
            ],
        )
        .await?;
        let learner_view = workspace(&combined, &learning_course).await?;
        assert_eq!(learner_view["access"]["learner"], true);
        assert_eq!(learner_view["access"]["client"], false);
        assert_eq!(learner_view["access"]["teacher"], false);

        let room = rpc(
            &db,
            &admin,
            "academy_ensure_course_chat",
            &[RpcArg::Str(&learning_course)],
        )
        .await?;
        let room_id = room.as_str().expect("room id").to_owned();
        let rooms = rpc(
            &db,
            &combined,
            "course_chat_rooms",
            &[RpcArg::Str(&learning_course)],
        )
        .await?;
        assert!(
            rooms
                .as_array()
                .expect("rooms array")
                .iter()
                .any(|r| r.get("id").and_then(Value::as_str) == Some(room_id.as_str())
                    && r.get("can_post").and_then(Value::as_bool) == Some(true)),
            "a mixed enrolled learner can use the same scoped course room"
        );
        let msg_key = random_uuid();
        rpc(
            &db,
            &combined,
            "send_course_chat_message",
            &[
                RpcArg::Str(&room_id),
                RpcArg::Str("Fictional classroom reply"),
                RpcArg::Str(&msg_key),
            ],
        )
        .await?;

        let without_learner =
            change("participant", Some(&learning_org), false, all_rev, &combined).await?;
        let without_learner_rev = without_learner["revision"]
            .as_str()
            .expect("without_learner revision");
        assert_eq!(without_learner["roles"], company_teacher["roles"]);
        assert_eq!(
            db.sql(&format!(
                "select status from public.course_enrolments where course_run_id={} and user_id={}",
                q(&learning_course),
                q(&combined)
            ))
            .await?,
            "removed"
        );

        let err = workspace(&combined, &learning_course)
            .await
            .expect_err("learning course after participant role removal must fail");
        assert!(err.matches("42501"), "{err}");

        let err = rpc(
            &db,
            &combined,
            "send_course_chat_message",
            &[
                RpcArg::Str(&room_id),
                RpcArg::Str("Fictional revoked reply"),
                RpcArg::Str(&random_uuid()),
            ],
        )
        .await
        .expect_err("chat message after participant role removal must fail");
        assert!(err.matches("42501"), "{err}");

        let another_company = change(
            "client",
            Some(&learning_org),
            true,
            without_learner_rev,
            &combined,
        )
        .await?;
        let another_company_rev = another_company["revision"]
            .as_str()
            .expect("another_company revision");
        let without_company = change(
            "client",
            Some(&company_org),
            false,
            another_company_rev,
            &combined,
        )
        .await?;
        let without_company_rev = without_company["revision"]
            .as_str()
            .expect("without_company revision");
        assert_eq!(
            workspace(&combined, &learning_course).await?["access"]["client"],
            true
        );
        let err = workspace(&combined, &company_course)
            .await
            .expect_err("company course after company role removal must fail");
        assert!(err.matches("42501"), "{err}");

        let without_teaching =
            change("lecturer", None, false, without_company_rev, &combined).await?;
        let without_teaching_rev = without_teaching["revision"]
            .as_str()
            .expect("without_teaching revision");
        assert_eq!(
            without_teaching["roles"]
                .as_array()
                .expect("roles array")
                .len(),
            1
        );
        let err = workspace(&combined, &teaching_course)
            .await
            .expect_err("teaching course after lecturer role removal must fail");
        assert!(err.matches("42501"), "{err}");

        let claim_id = confirmed["claim_id"].as_str().expect("claim_id");
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id={}",
                q(claim_id)
            ))
            .await?,
            "confirmed"
        );
        let my_course_ids: Vec<String> = rpc(&db, &combined, "my_course_workspaces", &[])
            .await?
            .as_array()
            .expect("my_course_workspaces array")
            .iter()
            .filter_map(|c| c.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect();
        assert_eq!(my_course_ids, vec![learning_course.clone()]);

        let manager_before = read(&manager).await?;
        let manager_before_rev = manager_before["revision"]
            .as_str()
            .expect("manager_before revision");
        let manager_with_teaching =
            change("lecturer", None, true, manager_before_rev, &manager).await?;
        let manager_with_teaching_rev = manager_with_teaching["revision"]
            .as_str()
            .expect("manager_with_teaching revision");
        let manager_roles: Vec<&str> = manager_with_teaching["roles"]
            .as_array()
            .expect("manager roles")
            .iter()
            .filter_map(|r| r.get("role").and_then(Value::as_str))
            .collect();
        assert_eq!(manager_roles, vec!["lecturer", "management"]);

        let candidates = rpc(
            &db,
            &admin,
            "academy_course_instructor_candidates",
            &[RpcArg::Str(&teaching_course), RpcArg::Str("")],
        )
        .await?;
        assert!(
            candidates
                .as_array()
                .expect("candidates array")
                .iter()
                .any(|c| c.get("id").and_then(Value::as_str) == Some(manager.as_str()))
        );

        change(
            "lecturer",
            None,
            false,
            manager_with_teaching_rev,
            &manager,
        )
        .await?;
        assert_eq!(assign(&manager, &manager).await?["status"], "not_eligible");

        let grace = AcademyTerms {
            issued_at: date_offset(now, -1.9)?,
            starts_at: date_offset(now, -1.8)?,
            expires_at: date_offset(now, -0.5)?,
            grace_until: date_offset(now, 2.0)?,
            ..terms
        };
        let grace_json = serde_json::to_string(&grace)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({}::jsonb)",
            q(&grace_json)
        ))
        .await?;
        assert_eq!(read(&combined).await?["can_write"], false);
        let err = change("lecturer", None, true, without_teaching_rev, &combined)
            .await
            .expect_err("role change during licence grace must fail");
        assert!(err.matches("42501"), "{err}");

        println!(
            "PASS {edition} exact role/scope unions, local administration, seat and revocation boundaries"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_composable_roles_self_hosted() {
    if !qa::require_portal_test_mode("db_academy_composable_roles_self_hosted") {
        return;
    }
    run_academy_composable_roles_edition("customer-self-hosted")
        .await
        .expect("db_academy_composable_roles_self_hosted failed");
}

#[tokio::test]
async fn db_academy_composable_roles_managed() {
    if !qa::require_portal_test_mode("db_academy_composable_roles_managed") {
        return;
    }
    run_academy_composable_roles_edition("customer-managed")
        .await
        .expect("db_academy_composable_roles_managed failed");
}
