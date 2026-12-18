//! Ported from `scripts/learning-program-db-tests.mjs`.
//! Exercises programme authority and progress through the actual course transactions.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::assert_zod_schema;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{random_uuid, run_bounded};

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching {pattern:?}, got: {err}"
    );
}

fn gateway(name: &str, verb: &str) -> String {
    format!(
        "set local request.path={};set local request.method={};set local request.headers='{{}}';select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(verb),
    )
}

fn courses_array(ids: &[&str]) -> String {
    let joined = ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
    format!("array[{joined}]::uuid[]")
}

async fn run_edition(edition: String) -> Result<(), QaError> {
    with_default_test_database("learning_program", move |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let learner = random_uuid();
        let other_learner = random_uuid();
        let colleague = random_uuid();
        let org = random_uuid();
        let other = random_uuid();
        let template_one = random_uuid();
        let template_two = random_uuid();
        let first = random_uuid();
        let second = random_uuid();
        let other_run = random_uuid();
        let draft = random_uuid();
        let session_one = random_uuid();
        let session_two = random_uuid();
        let program = random_uuid();
        let class_a = random_uuid();
        let class_b = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&company, "client"),
            (&other_company, "client"),
            (&learner, "participant"),
            (&other_learner, "participant"),
            (&colleague, "participant"),
        ];
        let internal = edition == "internal";

        let academy_ctx = if !internal {
            let now = now_ms();
            let date = |days: f64| -> Result<String, QaError> {
                format_utc_millis(now + (days * 86_400_000.0).round() as i64)
            };
            let expected = AcademyTerms {
                installation_id: random_uuid(),
                edition: edition.clone(),
                release_commit: "a5".repeat(20),
                issued_at: date(-3.0)?,
                starts_at: date(-2.0)?,
                expires_at: date(7.0)?,
                grace_until: date(9.0)?,
                modules: ["lms-standard".to_owned()],
                limits: AcademyLimits {
                    seat_count: 20,
                    storage_bytes: 1_000_000,
                    api_requests_per_minute: 100,
                },
            };
            let keypair = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&expected, &keypair.signing_key)?;
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: envelope.clone(),
                    public_key: keypair.verifying_key,
                    expected: AcademyExpected::from(&expected),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            configure_academy_course_access(
                &db,
                &AcademyCourseAccessOptions {
                    envelope,
                    public_key: keypair.verifying_key,
                    expected: AcademyExpected::from(&expected),
                    now_ms: Some(now),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;
            Some((now, expected, keypair))
        } else {
            None
        };

        let user_values = roles
            .iter()
            .enumerate()
            .map(|(index, (id, _))| format!("({}, 'program-{index}@example.invalid', now())", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users (id,email,email_confirmed_at) values
        {user_values};
      insert into public.user_roles(user_id,role) values {role_values};
      insert into public.organisations(id,name) values ({org},'Fictional Programme Company'),({other},'Another Fictional Company');
      insert into public.client_organisation_memberships(user_id,organisation_id) values
        ({company},{org}),({other_company},{other});
      insert into public.course_templates(id,title) values ({template_one},'Module one'),({template_two},'Module two');
      insert into public.course_runs(id,template_id,organisation_id,published,time_zone) values
        ({first},{template_one},{org},true,'UTC'),
        ({second},{template_two},{org},true,'UTC'),
        ({other_run},{template_one},{other},true,'UTC'),
        ({draft},{template_two},{org},false,'UTC');
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
        ({session_one},{first},now()-interval '4 days',now()-interval '4 days' + interval '1 hour'),
        ({session_two},{second},now()-interval '2 days',now()-interval '2 days' + interval '1 hour');
      with accepted as (
        insert into private.company_participant_link_requests(
          organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
        ) select member.company,{admin},gen_random_uuid(),profile.luminovia_user_id,
          member.person,'accepted',now()+interval '1 day'
        from (values ({org}::uuid,{learner}::uuid),({org}::uuid,{colleague}::uuid),
          ({other}::uuid,{other_learner}::uuid)) member(company,person)
        join public.profiles profile on profile.id=member.person returning id,organisation_id,target_user_id
      )
      insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
      select organisation_id,target_user_id,'active',id,{admin},now() from accepted;
      insert into private.course_classes(id,organisation_id,name) values
        ({class_a},{org},'Fictional Class A'),({class_b},{org},'Fictional Class B');
      insert into private.course_class_assignments(course_id,organisation_id,class_id,version) values
        ({first},{org},{class_b},1);",
            org = q(&org),
            other = q(&other),
            company = q(&company),
            other_company = q(&other_company),
            template_one = q(&template_one),
            template_two = q(&template_two),
            first = q(&first),
            second = q(&second),
            other_run = q(&other_run),
            draft = q(&draft),
            session_one = q(&session_one),
            session_two = q(&session_two),
            admin = q(&admin),
            learner = q(&learner),
            colleague = q(&colleague),
            other_learner = q(&other_learner),
            class_a = q(&class_a),
            class_b = q(&class_b),
        ))
        .await?;

        let invoke = |who: &str, name: &str, args: &str, verb: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("{}select public.{name}({args});", gateway(name, verb));
            async move { db.actor(&who, &stmt).await }
        };
        let classes = |who: &str| {
            let fut = invoke(who, "learning_program_class_progress", &q(&program), "GET");
            async move {
                let raw = fut.await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                assert_zod_schema("learningProgramClassProgressResult", &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };
        let group_a = |participants: i64, participants_completed: i64, modules_completed: i64| {
            json!({
                "class_id": class_a,
                "class_name": "Fictional Class A",
                "participants": participants,
                "participants_completed": participants_completed,
                "module_slots": 2 * participants,
                "modules_completed": modules_completed,
            })
        };
        let place = |who: &str, learner_id: &str, class_id: Option<&str>, version: i64| {
            let class_sql = match class_id {
                None => "null".to_owned(),
                Some(id) => q(id),
            };
            invoke(
                who,
                "set_company_participant_class",
                &format!("{},{},{class_sql},{version}", q(&org), q(learner_id)),
                "POST",
            )
        };
        assert_rejects(place(&other_company, &learner, Some(&class_a), 1).await, "42501");
        place(&company, &learner, Some(&class_a), 1).await?;
        place(&admin, &colleague, Some(&class_b), 1).await?;
        assert_rejects(place(&company, &learner, Some(&class_b), 1).await, "PT409");

        let view = |who: &str, target: Option<&str>| {
            let arg = target.map(q).unwrap_or_default();
            let fut = invoke(who, "learning_programs", &arg, "GET");
            async move {
                let raw = fut.await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                assert_zod_schema("learningProgramsResult", &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };
        let save = |who: &str, ids: &[&str], title: &str, version: i64, archive: bool| {
            invoke(
                who,
                "save_learning_program",
                &format!(
                    "{},{},{},'Fictional two course programme',true,{},{archive},{version}",
                    q(&program),
                    q(&org),
                    q(title),
                    courses_array(ids)
                ),
                "POST",
            )
        };
        let enrol = |who: &str, target: &str| {
            invoke(
                who,
                "enrol_learning_program",
                &format!("{},{},1", q(&program), q(target)),
                "POST",
            )
        };
        let start = |who: &str, course: &str| {
            invoke(
                who,
                "start_learning_program_course",
                &format!("{},{}", q(&program), q(course)),
                "POST",
            )
        };
        let lesson_action = if internal {
            "course_workspace_action"
        } else {
            "academy_learning_action"
        };
        let progress = |who: &str| {
            let fut = view(who, Some(&program));
            async move { Ok::<Value, QaError>(fut.await?["detail"]["progress"].clone()) }
        };
        let grades = |who: &str, target: Option<&str>, verb: &str| {
            let args = match target {
                Some(t) => format!("{},{}", q(&program), q(t)),
                None => q(&program),
            };
            let fut = invoke(who, "learning_program_grade_report", &args, verb);
            async move {
                let raw = fut.await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                assert_zod_schema("learningProgramGradeReport", &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };

        assert_rejects(
            save(
                &other_company,
                &[&first, &second],
                "Technical programme",
                0,
                false,
            )
            .await,
            "42501",
        );
        assert_rejects(
            save(
                &company,
                &[&first, &other_run],
                "Technical programme",
                0,
                false,
            )
            .await,
            "42501",
        );
        assert_rejects(
            save(&company, &[&first, &draft], "Technical programme", 0, false).await,
            "42501",
        );
        assert_rejects(
            save(&company, &[&first, &first], "Technical programme", 0, false).await,
            "22023",
        );
        assert_eq!(
            save(&company, &[&first, &second], "Technical programme", 0, false).await?,
            program
        );
        assert_eq!(
            save(&company, &[&first, &second], "Technical programme", 0, false).await?,
            program
        );
        assert_eq!(view(&company, Some(&program)).await?["detail"]["version"], 1);
        assert_eq!(classes(&company).await?, json!([]));
        assert_rejects(classes(&other_company).await, "42501");
        assert_rejects(classes(&learner).await, "42501");

        assert_eq!(
            view(&other_company, None).await?["programs"]
                .as_array()
                .expect("programs array")
                .len(),
            0
        );
        assert_rejects(view(&other_company, Some(&program)).await, "42501");
        assert_rejects(view(&learner, Some(&program)).await, "42501");
        assert_rejects(grades(&learner, None, "GET").await, "42501");
        assert_rejects(enrol(&company, &other_learner).await, "42501");
        println!(
            "PASS {edition} programme writes are retry-safe and reject foreign, draft and duplicate modules"
        );

        let (e1, e2) = tokio::join!(enrol(&company, &learner), enrol(&company, &learner));
        e1?;
        e2?;
        let prog = progress(&learner).await?;
        let step_states: Vec<&str> = prog["steps"]
            .as_array()
            .expect("steps array")
            .iter()
            .map(|s| s["state"].as_str().expect("state"))
            .collect();
        assert_eq!(step_states, vec!["in_progress", "locked"]);
        assert_rejects(start(&learner, &second).await, "PT409");
        assert_rejects(start(&colleague, &first).await, "42501");
        assert_eq!(
            view(&company, Some(&program)).await?["detail"]["roster"]
                .as_array()
                .expect("roster array")
                .len(),
            1
        );
        assert_rejects(
            save(&company, &[&first, &second], "Unsafe change", 1, false).await,
            "PT409",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_enrolments where user_id={}",
                q(&learner)
            ))
            .await?,
            "1"
        );
        println!(
            "PASS {edition} whole-programme enrolment creates one authorised starting course, roster scope and immutable rules"
        );

        let standard_workspace: Value = serde_json::from_str(
            &invoke(&learner, "course_workspace", &q(&first), "GET").await?,
        )?;
        assert_eq!(standard_workspace["lms_enabled"], false);
        assert_eq!(standard_workspace["access"]["learner"], true);
        assert_eq!(standard_workspace["learner_status"], "enrolled");
        invoke(&learner, "course_content_studio", &q(&first), "GET").await?;
        assert_rejects(
            invoke(&other_learner, "course_content_studio", &q(&first), "GET").await,
            "42501",
        );
        for who in [&admin, &learner] {
            for operation in ["course_exam_state", "course_gradebook"] {
                assert_rejects(invoke(who, operation, &q(&first), "GET").await, "42501");
            }
        }
        invoke(
            &admin,
            "manage_course_enrolment",
            &format!("{},{},'completed'", q(&first), q(&learner)),
            "POST",
        )
        .await?;
        let basic = progress(&learner).await?;
        assert_eq!(basic["steps"][0]["state"], "completed");
        assert_eq!(basic["steps"][0]["receipt_id"], Value::Null);
        assert_eq!(basic["steps"][1]["state"], "ready");
        println!(
            "PASS {edition} Standard course completion without a receipt unlocks the next module and exam and grade APIs reject staff"
        );

        if let Some((now, ref expected, ref keypair)) = academy_ctx {
            let upgraded = AcademyTerms {
                issued_at: format_utc_millis(now + (-2.9_f64 * 86_400_000.0).round() as i64)?,
                modules: ["lms".to_owned()],
                ..expected.clone()
            };
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: sign_academy_licence(&upgraded, &keypair.signing_key)?,
                    public_key: keypair.verifying_key,
                    expected: AcademyExpected::from(&upgraded),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
        } else {
            db.actor(
                &admin,
                &format!(
                    "select public.set_company_premium({},true,0,{});",
                    q(&org),
                    q(&random_uuid())
                ),
            )
            .await?;
        }

        let complete = |course: &str, session: &str| {
            let course = course.to_owned();
            let session = session.to_owned();
            let admin = admin.clone();
            let learner = learner.clone();
            let db = db.clone();
            async move {
                db.actor(
                    &admin,
                    &format!(
                        "{}select public.manage_course_enrolment({},{},'completed');",
                        gateway("manage_course_enrolment", "POST"),
                        q(&course),
                        q(&learner)
                    ),
                )
                .await?;
                db.actor(
                    &admin,
                    &format!(
                        "{}select public.save_course_session_attendance({},{},{},'present',null,null,'','',0);",
                        gateway("save_course_session_attendance", "POST"),
                        q(&course),
                        q(&session),
                        q(&learner)
                    ),
                )
                .await?;
                let raw = db
                    .actor(
                        &learner,
                        &format!(
                            "{}select public.{lesson_action}({},'completion_issue','{{}}',0);",
                            gateway(lesson_action, "POST"),
                            q(&course)
                        ),
                    )
                    .await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                Ok::<String, QaError>(parsed["id"].as_str().expect("receipt id").to_owned())
            }
        };
        let first_receipt = complete(&first, &session_one).await?;
        assert_eq!(classes(&company).await?, json!([group_a(1, 0, 1)]));

        assert_eq!(progress(&learner).await?["steps"][0]["receipt_id"], first_receipt);
        let prog_after = progress(&learner).await?;
        let step_states_after: Vec<&str> = prog_after["steps"]
            .as_array()
            .expect("steps array")
            .iter()
            .map(|s| s["state"].as_str().expect("state"))
            .collect();
        assert_eq!(step_states_after, vec!["completed", "ready"]);
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values({},'lecturer');",
            q(&learner)
        ))
        .await?;
        start(&learner, &second).await?;
        start(&learner, &second).await?;
        let second_receipt = complete(&second, &session_two).await?;
        assert_eq!(classes(&admin).await?, json!([group_a(1, 1, 2)]));
        enrol(&company, &colleague).await?;
        assert_eq!(
            classes(&company).await?,
            json!([
                group_a(1, 1, 2),
                {
                    "class_id": class_b,
                    "class_name": "Fictional Class B",
                    "participants": 1,
                    "participants_completed": 0,
                    "module_slots": 2,
                    "modules_completed": 0,
                }
            ])
        );
        place(&company, &colleague, Some(&class_a), 2).await?;
        assert_eq!(classes(&company).await?, json!([group_a(2, 1, 2)]));
        let class_options = view(&company, Some(&program)).await?["detail"].clone();
        assert_eq!(
            class_options["classes"]
                .as_array()
                .expect("classes array")
                .len(),
            2
        );
        assert_eq!(
            class_options["roster"]
                .as_array()
                .expect("roster array")
                .iter()
                .find(|person| person["id"].as_str() == Some(colleague.as_str()))
                .expect("colleague in roster")["placement"],
            json!({ "class_id": class_a, "version": 3 })
        );
        assert_eq!(view(&learner, Some(&program)).await?["detail"]["classes"], Value::Null);
        assert_eq!(view(&learner, Some(&program)).await?["detail"]["roster"], Value::Null);

        // Retained reports use only the latest released rounded score for each
        // programme course. These frozen rows include a newer unpublished review.
        let empty_grades = json!({ "grade_count": 0, "mean_percent": null, "grades": [] });
        assert_eq!(grades(&learner, None, "GET").await?, empty_grades);
        assert_eq!(
            view(&admin, Some(&program)).await?["detail"]["can_read_grades"],
            true
        );
        assert_eq!(
            view(&company, Some(&program)).await?["detail"]["can_read_grades"],
            false
        );
        assert_eq!(
            view(&learner, Some(&program)).await?["detail"]["can_read_grades"],
            false
        );
        assert_rejects(grades(&company, Some(&learner), "GET").await, "42501");
        assert_rejects(grades(&other_company, Some(&learner), "GET").await, "42501");
        assert_rejects(grades(&learner, Some(&colleague), "GET").await, "42501");
        assert_rejects(grades(&admin, Some(&other_learner), "GET").await, "42501");
        db.sql(&format!(
            "
        insert into private.course_weighted_policies(run_id,version,threshold,missing_required,separate_reviewer,items,created_by)
          select run,1,70,'block',false,'[{{\"key\":\"quiz\",\"treatment\":\"required\",\"weight\":100,\"label\":null}}]',{admin}
          from (values ({first}::uuid),({second}::uuid)) course(run);
        insert into private.course_weighted_reviews(run_id,user_id,revision,policy_version,prior_release,fingerprint,snapshot,reason,reviewed_by)
          select course.run,{learner},course.revision,1,0,repeat('f',64),
            jsonb_build_object('percent',course.mark,'passed',course.mark >= 70,
              'basis',jsonb_build_object('private','Fictional review evidence')),'Fictional staff note',{admin}
          from (values ({first}::uuid,1,49),({first}::uuid,2,82.25),({first}::uuid,3,99),
            ({second}::uuid,1,65.50)) course(run,revision,mark);
        insert into private.course_weighted_releases(run_id,user_id,revision,review_revision,released_by)
          select course.run,{learner},course.revision,course.revision,{admin}
          from (values ({first}::uuid,1),({first}::uuid,2),({second}::uuid,1)) course(run,revision);
      ",
            admin = q(&admin),
            first = q(&first),
            second = q(&second),
            learner = q(&learner),
        ))
        .await?;
        let report = grades(&learner, None, "GET").await?;
        assert_eq!(grades(&admin, Some(&learner), "POST").await?, report);
        assert_eq!(report["grade_count"], 2);
        assert_eq!(report["mean_percent"], 73.88);
        let grade_tuples: Vec<Value> = report["grades"]
            .as_array()
            .expect("grades array")
            .iter()
            .map(|g| json!([g["course_id"], g["revision"], g["percent"], g["passed"]]))
            .collect();
        assert_eq!(
            grade_tuples,
            vec![
                json!([first, 2, 82.25, true]),
                json!([second, 1, 65.5, false]),
            ]
        );
        assert_eq!(grades(&colleague, None, "GET").await?, empty_grades);
        assert_eq!(grades(&admin, Some(&colleague), "GET").await?, empty_grades);
        let cohort = |who: &str, search: &str, offset: i64| {
            let fut = invoke(
                who,
                "learning_program_cohort_grades",
                &format!("{},{},{offset}", q(&program), q(search)),
                "GET",
            );
            async move {
                let raw = fut.await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                assert_zod_schema("learningProgramCohortGrades", &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };
        let page = cohort(&admin, "", 0).await?;
        assert_eq!(page["more"], false);
        assert_eq!(
            page["rows"]
                .as_array()
                .expect("rows array")
                .iter()
                .find(|r| r["participant_id"].as_str() == Some(learner.as_str()))
                .expect("learner row")["report"],
            report
        );
        assert_eq!(
            page["rows"]
                .as_array()
                .expect("rows array")
                .iter()
                .find(|r| r["participant_id"].as_str() == Some(colleague.as_str()))
                .expect("colleague row")["report"],
            empty_grades
        );
        assert_eq!(
            cohort(&admin, "no possible learner match", 0).await?,
            json!({ "rows": [], "more": false })
        );
        assert_eq!(
            cohort(&admin, "", 30).await?,
            json!({ "rows": [], "more": false })
        );
        for who in [&company, &other_company, &learner] {
            assert_rejects(cohort(who, "", 0).await, "42501");
        }
        db.sql(&format!(
            "update public.course_enrolments set status='removed' where course_run_id={} and user_id={}",
            q(&first),
            q(&learner)
        ))
        .await?;
        let grades_course_ids = |val: &Value| -> Vec<String> {
            val["grades"]
                .as_array()
                .expect("grades array")
                .iter()
                .map(|g| g["course_id"].as_str().expect("course_id").to_owned())
                .collect()
        };
        assert_eq!(
            grades_course_ids(&grades(&learner, None, "GET").await?),
            vec![second.clone()]
        );
        assert_eq!(
            grades_course_ids(&grades(&admin, Some(&learner), "GET").await?),
            vec![second.clone()]
        );
        db.sql(&format!(
            "update public.course_enrolments set status='completed' where course_run_id={} and user_id={}",
            q(&first),
            q(&learner)
        ))
        .await?;
        println!(
            "PASS {edition} programme grade reports use frozen scoped releases, exclude drafts, and hide removed enrolments"
        );

        place(&company, &colleague, None, 3).await?;
        assert_eq!(classes(&company).await?, json!([group_a(1, 1, 2)]));
        place(&company, &colleague, Some(&class_a), 4).await?;

        // Unpublishing a course removes access to its content, while a valid
        // receipt still counts in both the learner and class results.
        db.sql(&format!(
            "update public.course_runs set published=false where id={}",
            q(&second)
        ))
        .await?;
        let hidden_course_progress = progress(&learner).await?;
        assert_eq!(hidden_course_progress["steps"][1]["can_open"], false);
        assert_eq!(
            grades_course_ids(&grades(&learner, None, "GET").await?),
            vec![first.clone()]
        );
        assert_eq!(hidden_course_progress["completed"], 2);
        assert_eq!(classes(&company).await?, json!([group_a(2, 1, 2)]));
        db.sql(&format!(
            "update public.course_runs set published=true where id={}",
            q(&second)
        ))
        .await?;

        assert_eq!(progress(&learner).await?["steps"][1]["receipt_id"], second_receipt);
        assert!(
            progress(&learner).await?["completed_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        assert_eq!(
            view(&company, Some(&program)).await?["detail"]["roster"]
                .as_array()
                .expect("roster array")
                .iter()
                .find(|person| person["id"].as_str() == Some(learner.as_str()))
                .expect("learner in roster")["progress"]["completed"],
            2
        );

        let elective_programme = random_uuid();
        let optional_run = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id,published,time_zone)
        values ({},{},{},true,'UTC');",
            q(&optional_run),
            q(&template_two),
            q(&org)
        ))
        .await?;
        invoke(
            &company,
            "save_learning_program",
            &format!(
                "{},{},'Required and elective programme','',true,{},false,0",
                q(&elective_programme),
                q(&org),
                courses_array(&[&first, &second, &optional_run])
            ),
            "POST",
        )
        .await?;
        let curriculum = json!({
            "overview": "Apply the foundation in one workshop",
            "elective_count": 1,
            "steps": {
                first.clone(): {
                    "required": true,
                    "objectives": "Review the foundation",
                    "remediation": "Repeat the practice",
                },
                second.clone(): {
                    "required": false,
                    "objectives": "Practise the method",
                    "remediation": "",
                },
                optional_run.clone(): {
                    "required": false,
                    "objectives": "Try another workshop",
                    "remediation": "",
                },
            },
        });
        let configure = |who: &str, content: Value, version: i64| {
            let serialized = serde_json::to_string(&content).expect("serialize curriculum");
            invoke(
                who,
                "configure_learning_program_curriculum",
                &format!("{},{}::jsonb,{version}", q(&elective_programme), q(&serialized)),
                "POST",
            )
        };
        assert_rejects(configure(&learner, curriculum.clone(), 1).await, "42501");
        let mut too_many_electives = curriculum.clone();
        too_many_electives["elective_count"] = json!(3);
        assert_rejects(configure(&company, too_many_electives, 1).await, "22023");
        assert_eq!(configure(&company, curriculum.clone(), 1).await?, "2");
        assert_eq!(configure(&company, curriculum.clone(), 1).await?, "2");
        invoke(
            &company,
            "enrol_learning_program",
            &format!("{},{},2", q(&elective_programme), q(&learner)),
            "POST",
        )
        .await?;
        let elective_view = || {
            let fut = view(&learner, Some(&elective_programme));
            async move { Ok::<Value, QaError>(fut.await?["detail"].clone()) }
        };
        let elective_class_progress = || {
            let fut = invoke(
                &company,
                "learning_program_class_progress",
                &q(&elective_programme),
                "GET",
            );
            async move {
                let raw = fut.await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                assert_zod_schema("learningProgramClassProgressResult", &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };
        let finished_electives = elective_view().await?;
        let mut expected_curriculum = curriculum.clone();
        expected_curriculum["revision"] = json!(2);
        assert_eq!(finished_electives["curriculum"], expected_curriculum);
        assert_eq!(finished_electives["progress"]["completed"], 2);
        assert_eq!(finished_electives["progress"]["total"], 2);
        assert!(
            finished_electives["progress"]["completed_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        assert_eq!(elective_class_progress().await?, json!([group_a(1, 1, 2)]));
        let credited: Vec<bool> = finished_electives["progress"]["steps"]
            .as_array()
            .expect("steps array")
            .iter()
            .map(|step| step["completion_credited"].as_bool().expect("completion_credited"))
            .collect();
        assert_eq!(credited, vec![true, true, false]);
        let mut other_overview = curriculum.clone();
        other_overview["overview"] = json!("Another version");
        assert_rejects(configure(&company, other_overview, 2).await, "PT409");

        let revoke_payload = json!({ "id": second_receipt, "reason": "Fictional review" }).to_string();
        invoke(
            &admin,
            lesson_action,
            &format!("{},'completion_revoke',{},0", q(&second), q(&revoke_payload)),
            "POST",
        )
        .await?;
        let revoked_electives = elective_view().await?["progress"].clone();
        assert_eq!(revoked_electives["completed_at"], Value::Null);
        assert_eq!(revoked_electives["completed"], 1);
        assert_eq!(elective_class_progress().await?, json!([group_a(1, 0, 1)]));
        println!(
            "PASS {edition} versioned programme curriculum, receipt-based elective completion and revocation"
        );
        assert_eq!(progress(&learner).await?["completed_at"], Value::Null);
        assert_eq!(progress(&learner).await?["completed"], 1);
        assert_eq!(classes(&company).await?, json!([group_a(2, 0, 1)]));
        println!(
            "PASS {edition} class progress follows current placements and valid receipts with no learner data or foreign access"
        );
        println!(
            "PASS {edition} canonical attendance and completion unlock the next module, and revocation withdraws the programme proof"
        );

        // An alternative gate uses receipt authority without making its
        // non-selected courses optional for the whole-programme certificate.
        let alternative = random_uuid();
        let last = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id,published,time_zone)
        values ({},{},{},true,'UTC');",
            q(&last),
            q(&template_one),
            q(&org)
        ))
        .await?;
        let save_alternative = |ids: &[&str], version: i64| {
            invoke(
                &company,
                "save_learning_program",
                &format!(
                    "{},{},'Alternative path','',true,{},false,{version}",
                    q(&alternative),
                    q(&org),
                    courses_array(ids)
                ),
                "POST",
            )
        };
        let set_gate = |who: &str, mode: &str, required: &[i64], version: i64| {
            let req_str = required
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",");
            invoke(
                who,
                "set_learning_program_prerequisite",
                &format!(
                    "{},3,{},array[{req_str}]::integer[],{version}",
                    q(&alternative),
                    q(mode)
                ),
                "POST",
            )
        };
        let activate_alternative = |who: &str| {
            invoke(
                who,
                "start_learning_program_course",
                &format!("{},{}", q(&alternative), q(&last)),
                "POST",
            )
        };
        let enrol_alternative = |who: &str, version: i64| {
            invoke(
                &company,
                "enrol_learning_program",
                &format!("{},{},{version}", q(&alternative), q(who)),
                "POST",
            )
        };
        save_alternative(&[&first, &second, &last], 0).await?;
        assert_rejects(set_gate(&other_company, "all", &[1, 2], 1).await, "42501");
        assert_rejects(set_gate(&learner, "all", &[1, 2], 1).await, "42501");
        assert_rejects(set_gate(&company, "all", &[2, 3], 1).await, "22023");
        assert_rejects(set_gate(&company, "all", &[1, 1], 1).await, "22023");
        set_gate(&company, "all", &[2, 1], 1).await?;
        assert_eq!(view(&company, Some(&alternative)).await?["detail"]["version"], 2);
        assert_rejects(set_gate(&company, "any", &[1, 2], 1).await, "PT409");
        assert_rejects(save_alternative(&[&second, &first, &last], 2).await, "PT409");
        let (r0, r1) = tokio::join!(
            set_gate(&company, "any", &[2, 1], 2),
            set_gate(&admin, "all", &[1], 2),
        );
        let settled = [&r0, &r1];
        assert_eq!(settled.iter().filter(|r| r.is_ok()).count(), 1);
        let rejected_err = settled
            .iter()
            .find_map(|r| r.as_ref().err())
            .expect("one concurrent rule write must fail");
        assert!(rejected_err.matches("PT409"), "expected PT409, got {rejected_err}");
        if r0.is_err() {
            set_gate(&company, "any", &[1, 2], 3).await?;
        }
        // An identical retry returns success without adding another revision.
        let version = view(&company, Some(&alternative)).await?["detail"]["version"]
            .as_i64()
            .expect("version");
        set_gate(&company, "any", &[1, 2], version - 1).await?;
        let alternative_programme = view(&company, Some(&alternative)).await?["detail"].clone();
        assert_eq!(alternative_programme["version"], version);
        assert_eq!(
            alternative_programme["path_rules"],
            json!({ "3": { "mode": "any", "positions": [1, 2] } })
        );
        enrol_alternative(&learner, version).await?;
        enrol_alternative(&colleague, version).await?;
        assert_rejects(set_gate(&company, "all", &[], version).await, "PT409");
        let learner_path = view(&learner, Some(&alternative)).await?["detail"].clone();
        assert_eq!(learner_path["path_rules"], Value::Null);
        assert_eq!(learner_path["progress"]["completed"], 1);
        assert_eq!(learner_path["progress"]["completed_at"], Value::Null);
        assert_eq!(learner_path["progress"]["steps"][2]["state"], "ready");
        let blocked = view(&colleague, Some(&alternative)).await?["detail"]["progress"]["steps"][2]
            .clone();
        assert_eq!(blocked["state"], "locked");
        assert_eq!(
            blocked["prerequisites"],
            json!({
                "mode": "any",
                "items": [
                    { "position": 1, "title": "Module one", "completed": false },
                    { "position": 2, "title": "Module two", "completed": false },
                ],
            })
        );
        assert_rejects(activate_alternative(&colleague).await, "PT409");
        let change_exception = |who: &str, active: bool, expected: i64| {
            invoke(
                who,
                "set_learning_program_path_exception",
                &format!(
                    "{},{},3,{active},{},{expected}",
                    q(&alternative),
                    q(&colleague),
                    q("Verified learning accommodation")
                ),
                "POST",
            )
        };
        assert_rejects(change_exception(&company, true, 0).await, "42501");
        assert_rejects(change_exception(&learner, true, 0).await, "42501");
        assert_eq!(change_exception(&admin, true, 0).await?, "1");
        assert_eq!(change_exception(&admin, true, 0).await?, "1");
        let excepted = view(&colleague, Some(&alternative)).await?["detail"]["progress"].clone();
        assert_eq!(excepted["steps"][2]["state"], "ready");
        assert_eq!(
            excepted["steps"][2]["prerequisite_exception"],
            json!({ "active": true, "revision": 1 })
        );
        assert_eq!(excepted["completed_at"], Value::Null);
        assert!(!excepted.to_string().contains("Verified learning accommodation"));
        assert_rejects(change_exception(&admin, false, 0).await, "PT409");
        assert_eq!(change_exception(&admin, false, 1).await?, "2");
        assert_eq!(
            view(&colleague, Some(&alternative)).await?["detail"]["progress"]["steps"][2]["state"],
            "locked"
        );
        assert_rejects(activate_alternative(&colleague).await, "PT409");
        activate_alternative(&learner).await?;
        assert_eq!(
            view(&learner, Some(&alternative)).await?["detail"]["progress"]["steps"][2]["state"],
            "in_progress"
        );
        let alt_revoke_payload = json!({
            "id": first_receipt,
            "reason": "Fictional alternative prerequisite review",
        })
        .to_string();
        invoke(
            &admin,
            lesson_action,
            &format!("{},'completion_revoke',{},0", q(&first), q(&alt_revoke_payload)),
            "POST",
        )
        .await?;
        assert_eq!(
            view(&learner, Some(&alternative)).await?["detail"]["progress"]["steps"][2]["state"],
            "locked"
        );
        assert_rejects(activate_alternative(&learner).await, "PT409");
        println!(
            "PASS {edition} alternative prerequisites are versioned, scoped and revoked against current receipts"
        );

        save(&company, &[&first, &second], "Technical programme", 1, true).await?;
        assert_eq!(view(&learner, Some(&program)).await?["detail"]["archived"], true);
        assert_eq!(grades(&learner, None, "GET").await?, report);
        if let Some((now, ref expected, _)) = academy_ctx {
            let renew = |changes: Value| {
                let db = db.clone();
                let mut merged = serde_json::to_value(expected).expect("serialize expected");
                if let (Some(dst), Some(src)) = (merged.as_object_mut(), changes.as_object()) {
                    dst.insert("modules".to_owned(), json!(["lms"]));
                    for (k, v) in src {
                        dst.insert(k.clone(), v.clone());
                    }
                }
                async move {
                    let serialized = serde_json::to_string(&merged)?;
                    db.sql(&format!(
                        "select private.apply_verified_installation_licence({}::jsonb);",
                        q(&serialized)
                    ))
                    .await
                }
            };
            let date = |days: f64| format_utc_millis(now + (days * 86_400_000.0).round() as i64);
            renew(json!({
                "issued_at": date(-2.75)?,
                "starts_at": date(-2.5)?,
                "expires_at": date(-1.0)?,
            }))
            .await?;
            assert_eq!(grades(&learner, None, "GET").await?, report);
            assert_eq!(grades(&admin, Some(&learner), "GET").await?, report);
            renew(json!({
                "issued_at": date(-2.5)?,
                "starts_at": date(-2.25)?,
                "expires_at": date(-1.0)?,
                "grace_until": date(-0.5)?,
            }))
            .await?;
            assert_rejects(grades(&learner, None, "GET").await, "42501");
            assert_rejects(grades(&admin, Some(&learner), "GET").await, "42501");
            renew(json!({
                "issued_at": date(-2.25)?,
                "starts_at": date(-2.0)?,
            }))
            .await?;
            assert_eq!(grades(&learner, None, "GET").await?, report);
            println!(
                "PASS {edition} programme grade reports are readable in grace, denied after expiry, and retained after renewal"
            );
        }
        assert_rejects(enrol(&company, &colleague).await, "PT409");
        db.sql(&format!(
            "update private.company_participant_memberships set status='removed',removed_at=now()
      where organisation_id={} and user_id={}",
            q(&org),
            q(&learner)
        ))
        .await?;
        assert_rejects(view(&learner, Some(&program)).await, "42501");
        assert_rejects(grades(&learner, None, "GET").await, "42501");
        assert_rejects(grades(&admin, Some(&learner), "GET").await, "42501");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_weighted_releases where user_id={}",
                q(&learner)
            ))
            .await?,
            "3"
        );
        assert_eq!(classes(&company).await?, json!([group_a(1, 0, 0)]));
        if internal {
            db.actor(
                &admin,
                &format!(
                    "select public.set_company_premium({},false,1,{});",
                    q(&org),
                    q(&random_uuid())
                ),
            )
            .await?;
            assert_eq!(view(&company, Some(&program)).await?["detail"]["id"], program);
            assert_eq!(classes(&company).await?, json!([group_a(1, 0, 0)]));
            assert_rejects(grades(&admin, Some(&colleague), "GET").await, "42501");
        }
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.learning_programs(uuid,uuid,text)','EXECUTE')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.learning_program_grade_report(uuid,uuid)','EXECUTE')")
                .await?,
            "f"
        );
        println!(
            "PASS {edition} archive, membership removal, Premium entitlement and anonymous grants"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_learning_program() {
    if !require_portal_test_mode("db_learning_program") {
        return;
    }
    let editions = ["internal", "customer-self-hosted", "customer-managed"];
    let selected: Vec<String> = match std::env::var("PORTAL_LEARNING_PROGRAM_EDITION") {
        Ok(req) if !req.is_empty() => {
            assert!(
                editions.contains(&req.as_str()),
                "unexpected PORTAL_LEARNING_PROGRAM_EDITION: {req}"
            );
            vec![req]
        }
        _ => editions.into_iter().map(str::to_owned).collect(),
    };
    let count = selected.len();
    run_bounded(selected, count, |edition, _| async move {
        run_edition(edition).await
    })
    .await
    .expect("db_learning_program failed");
}
