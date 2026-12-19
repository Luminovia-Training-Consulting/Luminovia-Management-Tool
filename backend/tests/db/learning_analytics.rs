//! Ported from `scripts/learning-analytics-db-tests.mjs`.
//! Exercise the published report through the actual database access gate in each edition.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::{ContractValidator, assert_zod_schema};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone, Copy)]
enum SqlArg<'a> {
    Str(&'a str),
    Int(i64),
    Bool(bool),
    Null,
}

impl SqlArg<'_> {
    fn to_sql(self) -> String {
        match self {
            Self::Str(s) => q(s),
            Self::Int(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Null => "null".to_owned(),
        }
    }
}

async fn rpc(
    db: &TestDatabase,
    id: &str,
    name: &str,
    args: &[SqlArg<'_>],
) -> Result<Value, QaError> {
    let args_sql = args
        .iter()
        .map(|arg| arg.to_sql())
        .collect::<Vec<_>>()
        .join(",");
    let stmt = format!(
        "
      set local request.path={};
      set local request.method='POST';
      select public.require_portal_access();
      select public.{name}({args_sql})
    ",
        q(&format!("/rpc/{name}")),
    );
    let raw = db.actor(id, &stmt).await?;
    if raw.trim().is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&raw)?)
    }
}

fn assert_denied<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected 42501 denial");
    assert!(err.matches("42501"), "expected 42501, got {err}");
}

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_learning_analytics() {
    if !crate::qa::require_portal_test_mode("db_learning_analytics") {
        return;
    }

    for edition in ["internal", "customer-managed", "customer-self-hosted"] {
        with_default_test_database("learning_analytics", |db| async move {
            let admin = random_uuid();
            let manager = random_uuid();
            let company = random_uuid();
            let foreign = random_uuid();
            let teacher = random_uuid();
            let learner = random_uuid();
            let second = random_uuid();
            let withdrawn = random_uuid();

            let org = random_uuid();
            let other = random_uuid();
            let template = random_uuid();
            let finished = random_uuid();
            let upcoming = random_uuid();
            let unrelated = random_uuid();
            let first = random_uuid();
            let last = random_uuid();
            let future = random_uuid();
            let class_id = random_uuid();

            let roles = [
                (&admin, "admin"),
                (&manager, "management"),
                (&company, "client"),
                (&foreign, "client"),
                (&teacher, "lecturer"),
                (&learner, "participant"),
                (&second, "participant"),
                (&withdrawn, "participant"),
            ];

            let now = now_ms();
            let day = |offset_days: f64| -> Result<String, QaError> {
                format_utc_millis(now + (offset_days * 86_400_000.0).round() as i64)
            };

            let terms = AcademyTerms {
                installation_id: random_uuid(),
                edition: edition.to_owned(),
                release_commit: "c7".repeat(20),
                issued_at: day(-6.0)?,
                starts_at: day(-5.0)?,
                expires_at: day(10.0)?,
                grace_until: day(20.0)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 40,
                    storage_bytes: 1_000_000,
                    api_requests_per_minute: 100,
                },
            };

            if edition != "internal" {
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
                        envelope,
                        public_key: key.verifying_key,
                        expected,
                        now_ms: Some(now),
                        enabled: true,
                        release_pdf_brand: None,
                    },
                )
                .await?;
            }

            let users_values = roles
                .iter()
                .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let roles_values = roles
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "
      insert into auth.users(id,email,email_confirmed_at) values
        {users_values};
      insert into public.user_roles(user_id,role) values
        {roles_values};
      update public.profiles set time_zone='Australia/Brisbane' where id={};
      insert into public.organisations(id,name) values
        ({},'Fictional analytics academy'),({},'Other academy');
      insert into public.client_organisation_memberships(user_id,organisation_id) values
        ({},{}),({},{});
      insert into public.course_templates(id,title) values ({},'Fictional analytics course');
      insert into public.course_runs(id,template_id,organisation_id,published) values
        ({},{},{},true),
        ({},{},{},true),
        ({},{},{},true);
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
        ({},{},now()-interval '4 hours',now()-interval '3 hours'),
        ({},{},now()-interval '3 hours',now()-interval '1 hour'),
        ({},{},now()+interval '5 days',now()+interval '5 days 1 hour');
      insert into private.course_classes(id,organisation_id,name) values
        ({},{},'Fictional class 100%');
      insert into private.course_class_assignments(course_id,organisation_id,class_id,version)
        values ({},{},{},1);
    ",
                q(&company),
                q(&org),
                q(&other),
                q(&company),
                q(&org),
                q(&foreign),
                q(&other),
                q(&template),
                q(&finished),
                q(&template),
                q(&org),
                q(&upcoming),
                q(&template),
                q(&org),
                q(&unrelated),
                q(&template),
                q(&other),
                q(&first),
                q(&finished),
                q(&last),
                q(&finished),
                q(&future),
                q(&upcoming),
                q(&class_id),
                q(&org),
                q(&finished),
                q(&org),
                q(&class_id),
            ))
            .await?;

            for person in [&learner, &second, &withdrawn] {
                let link = random_uuid();
                db.sql(&format!(
                    "
        insert into private.company_participant_link_requests
          (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
          select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day'
          from public.profiles where id={};
        insert into private.company_participant_memberships
          (organisation_id,user_id,status,link_request_id,invited_by,joined_at)
          values ({},{},'active',{},{},now());
      ",
                    q(&link),
                    q(&org),
                    q(&admin),
                    q(&random_uuid()),
                    q(person),
                    q(&org),
                    q(person),
                    q(&link),
                    q(&admin),
                ))
                .await?;
            }

            let job = random_uuid();
            let claim = random_uuid();
            let instructor_sql = if edition == "internal" {
                String::new()
            } else {
                format!(
                    "insert into private.academy_course_instructors(course_id,instructor_id,claim_id,assigned_by,request_id)
          values ({},{},{},{},{});",
                    q(&upcoming),
                    q(&teacher),
                    q(&claim),
                    q(&admin),
                    q(&random_uuid()),
                )
            };

            db.sql(&format!(
                "
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
        values ({},{},'Fictional assignment','Fictional academy','online','filled',100,'EUR','fixed_total',100,'Fictional terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
        values ({},{},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);
      {instructor_sql}
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by) values
        ({},{},'completed',{}),
        ({},{},'enrolled',{}),
        ({},{},'removed',{}),
        ({},{},'enrolled',{});
      insert into private.course_attendance(session_id,user_id,state,register_status,staff_note) values
        ({},{},'attended',null,'Private note'),
        ({},{},'absent','excused',''),
        ({},{},'reported',null,''),
        ({},{},'absent','absent',''),
        ({},{},'attended','present',''),
        ({},{},'attended','present','');
      insert into private.course_completion_records(run_id,user_id,snapshot,revoked_at) values
        ({},{},'{{\"private\":\"completion snapshot\"}}',null),
        ({},{},'{{}}',now());
    ",
                q(&job),
                q(&upcoming),
                q(&claim),
                q(&job),
                q(&teacher),
                q(&random_uuid()),
                q(&finished),
                q(&learner),
                q(&admin),
                q(&finished),
                q(&second),
                q(&admin),
                q(&finished),
                q(&withdrawn),
                q(&admin),
                q(&upcoming),
                q(&learner),
                q(&admin),
                q(&first),
                q(&learner),
                q(&last),
                q(&learner),
                q(&first),
                q(&second),
                q(&last),
                q(&second),
                q(&first),
                q(&withdrawn),
                q(&future),
                q(&learner),
                q(&finished),
                q(&learner),
                q(&finished),
                q(&second),
            ))
            .await?;

            let validator = if edition == "internal" {
                ContractValidator::portal()
            } else {
                ContractValidator::academy()
            };

            let from = day(-10.0)?[..10].to_owned();
            let until = day(15.0)?[..10].to_owned();

            let access = |id: &str| {
                let db = &db;
                let id = id.to_owned();
                async move {
                    let result = rpc(db, &id, "learning_analytics_access", &[]).await?;
                    validator.validate_rpc_response("learning_analytics_access", 200, &result)?;
                    assert_zod_schema("learningAnalyticsAccessSchema", &result)?;
                    Ok::<Value, QaError>(result)
                }
            };

            let report = |id: &str,
                          scope: &str,
                          organisation: Option<&str>,
                          status: &str,
                          search: &str,
                          page: i64,
                          end: &str| {
                let db = &db;
                let id = id.to_owned();
                let scope = scope.to_owned();
                let organisation = organisation.map(str::to_owned);
                let status = status.to_owned();
                let search = search.to_owned();
                let from = from.clone();
                let end = end.to_owned();
                async move {
                    let org_arg = match organisation.as_deref() {
                        Some(o) => SqlArg::Str(o),
                        None => SqlArg::Null,
                    };
                    let result = rpc(
                        db,
                        &id,
                        "learning_analytics_report",
                        &[
                            SqlArg::Str(&scope),
                            SqlArg::Str(&from),
                            SqlArg::Str(&end),
                            org_arg,
                            SqlArg::Str(&status),
                            SqlArg::Str(&search),
                            SqlArg::Int(page),
                        ],
                    )
                    .await?;
                    validator.validate_rpc_response("learning_analytics_report", 200, &result)?;
                    assert_zod_schema("learningAnalyticsReportSchema", &result)?;
                    Ok::<Value, QaError>(result)
                }
            };

            if edition == "internal" {
                assert_eq!(access(&company).await?["organisations"], json!([]));
                assert_denied(report(&company, "company", Some(&org), "all", "", 1, &until).await);
                let req_id = random_uuid();
                rpc(
                    &db,
                    &admin,
                    "set_company_premium",
                    &[
                        SqlArg::Str(&org),
                        SqlArg::Bool(true),
                        SqlArg::Int(0),
                        SqlArg::Str(&req_id),
                    ],
                )
                .await?;
            }

            let actual = report(&company, "company", Some(&org), "all", "", 1, &until).await?;
            assert_eq!(actual["time_zone"], "Australia/Brisbane");
            assert_eq!(
                actual["totals"],
                json!({
                    "courses": 2,
                    "upcoming": 1,
                    "participants": 2,
                    "enrolments": 3,
                    "completions": 1,
                    "certificates": 1,
                    "sessions": 3,
                    "minutes": 240.0,
                    "present": 1,
                    "absent": 1,
                    "excused": 1,
                })
            );
            let course_rows: Vec<(String, String, i64)> = actual["courses"]
                .as_array()
                .ok_or_else(|| QaError::new("courses array"))?
                .iter()
                .map(|c| {
                    Ok((
                        c["id"].as_str().unwrap_or_default().to_owned(),
                        c["status"].as_str().unwrap_or_default().to_owned(),
                        c["enrolments"].as_i64().unwrap_or(-1),
                    ))
                })
                .collect::<Result<Vec<_>, QaError>>()?;
            assert_eq!(
                course_rows,
                vec![
                    (upcoming.clone(), "upcoming".to_owned(), 1),
                    (finished.clone(), "finished".to_owned(), 2),
                ]
            );
            let months = actual["months"]
                .as_array()
                .ok_or_else(|| QaError::new("months array"))?;
            let finished_sum: i64 = months
                .iter()
                .map(|m| m["finished"].as_i64().unwrap_or(0))
                .sum();
            let enrolments_sum: i64 = months
                .iter()
                .map(|m| m["enrolments"].as_i64().unwrap_or(0))
                .sum();
            assert_eq!(finished_sum, 1);
            assert_eq!(enrolments_sum, 3);

            let actual_wire = serde_json::to_string(&actual)?;
            assert!(!actual_wire.contains(&learner));
            assert!(!actual_wire.contains("Private note"));

            assert_eq!(
                report(&company, "company", Some(&org), "all", "100%", 1, &until).await?["courses"]
                    [0]["id"],
                finished
            );
            assert_eq!(
                report(&company, "company", Some(&org), "all", "_", 1, &until).await?["totals"]
                    ["courses"],
                0
            );
            assert_eq!(
                report(&company, "company", Some(&org), "upcoming", "", 1, &until).await?["courses"]
                    [0]["id"],
                upcoming
            );
            assert_eq!(
                report(&company, "company", Some(&org), "all", "", 2, &until).await?["courses"]
                    .as_array()
                    .map(Vec::len),
                Some(0)
            );
            assert_rejected(
                report(&company, "company", Some(&org), "all", "", 1, &from).await,
                "22023",
            );

            let company_access = access(&company).await?;
            let company_orgs: Vec<&str> = company_access["organisations"]
                .as_array()
                .ok_or_else(|| QaError::new("organisations array"))?
                .iter()
                .filter_map(|entry| entry["id"].as_str())
                .collect();
            assert_eq!(company_orgs, vec![org.as_str()]);
            assert_eq!(access(&teacher).await?["organisations"], json!([]));
            assert_eq!(access(&manager).await?["staff"], true);

            if edition == "internal" {
                assert_denied(access(&learner).await);
            } else {
                assert_eq!(access(&learner).await?["staff"], false);
            }

            if edition == "internal" {
                // The portal's company identity is pinned by current SQL membership,
                // including when a caller skips the UI and supplies both linked org IDs.
                let workspaces = |who: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    async move { rpc(&db, &who, "my_course_workspaces", &[]).await }
                };
                let workspace = |who: &str, course: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let course = course.to_owned();
                    async move {
                        rpc(&db, &who, "course_workspace", &[SqlArg::Str(&course)]).await
                    }
                };
                let participants = |who: &str, company_id: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let company_id = company_id.to_owned();
                    async move {
                        rpc(
                            &db,
                            &who,
                            "company_participants",
                            &[SqlArg::Str(&company_id)],
                        )
                        .await
                    }
                };
                let ratings = |who: &str, company_id: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let company_id = company_id.to_owned();
                    async move {
                        rpc(
                            &db,
                            &who,
                            "course_instructor_rating_overview",
                            &[SqlArg::Str(&company_id)],
                        )
                        .await
                    }
                };
                let programmes = |who: &str, company_id: Option<&str>| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let company_id = company_id.map(str::to_owned);
                    async move {
                        let arg = match company_id.as_deref() {
                            Some(c) => SqlArg::Str(c),
                            None => SqlArg::Null,
                        };
                        rpc(
                            &db,
                            &who,
                            "learning_programs",
                            &[SqlArg::Null, arg, SqlArg::Str("")],
                        )
                        .await
                    }
                };
                let course_ids = |rows: Value| -> Result<HashSet<String>, QaError> {
                    Ok(rows
                        .as_array()
                        .ok_or_else(|| QaError::new("expected course rows array"))?
                        .iter()
                        .filter_map(|r| r["id"].as_str().map(str::to_owned))
                        .collect())
                };
                let own_courses: HashSet<String> =
                    [finished.clone(), upcoming.clone()].into_iter().collect();

                assert_eq!(course_ids(workspaces(&company).await?)?, own_courses);
                assert_eq!(course_ids(workspaces(&learner).await?)?, own_courses);
                assert_eq!(
                    workspace(&company, &finished).await?["access"]["client"],
                    true
                );
                let participant_ids: HashSet<String> = participants(&company, &org)
                    .await?
                    .as_array()
                    .ok_or_else(|| QaError::new("participants array"))?
                    .iter()
                    .filter_map(|r| r["user_id"].as_str().map(str::to_owned))
                    .collect();
                assert_eq!(
                    participant_ids,
                    [learner.clone(), second.clone(), withdrawn.clone()]
                        .into_iter()
                        .collect()
                );
                assert_eq!(
                    programmes(&company, Some(&org)).await?["organisations"][0]["id"],
                    org
                );
                assert_denied(workspace(&company, &unrelated).await);
                assert_denied(participants(&learner, &org).await);
                assert_denied(ratings(&company, &other).await);

                db.sql(&format!(
                    "insert into public.client_organisation_memberships(user_id, organisation_id)
        values ({},{})",
                    q(&company),
                    q(&other),
                ))
                .await?;
                assert_eq!(workspaces(&company).await?, json!([]));
                assert_eq!(access(&company).await?["organisations"], json!([]));
                assert_eq!(
                    programmes(&company, None).await?["organisations"],
                    json!([])
                );
                for (company_id, course) in [(&org, &finished), (&other, &unrelated)] {
                    assert_denied(workspace(&company, course).await);
                    assert_denied(participants(&company, company_id).await);
                    assert_denied(ratings(&company, company_id).await);
                    assert_denied(
                        report(&company, "company", Some(company_id), "all", "", 1, &until).await,
                    );
                    assert_denied(programmes(&company, Some(company_id)).await);
                    assert_denied(
                        rpc(
                            &db,
                            &company,
                            "company_class_directory",
                            &[SqlArg::Str(company_id)],
                        )
                        .await,
                    );
                }
                assert_eq!(
                    workspace(&manager, &finished).await?["access"]["manager"],
                    true
                );
                assert_eq!(course_ids(workspaces(&learner).await?)?, own_courses);

                db.sql(&format!(
                    "update public.client_organisation_memberships set removed_at=now()
        where user_id={} and organisation_id={}",
                    q(&company),
                    q(&other),
                ))
                .await?;
                assert_eq!(course_ids(workspaces(&company).await?)?, own_courses);
                assert_eq!(
                    report(&company, "company", Some(&org), "all", "", 1, &until).await?["totals"]
                        ["courses"],
                    2
                );

                let private_class = random_uuid();
                db.sql(&format!(
                    "insert into private.course_classes(id,organisation_id,name)
        values ({},{},'Hidden analytics cohort');
        insert into private.course_class_assignments(course_id,organisation_id,class_id,version)
        values ({},{},{},1)",
                    q(&private_class),
                    q(&org),
                    q(&upcoming),
                    q(&org),
                    q(&private_class),
                ))
                .await?;
                let personal = report(&teacher, "personal", None, "all", "", 1, &until).await?;
                assert_eq!(personal["courses"][0]["organisation"], "");
                assert_eq!(personal["courses"][0]["class_name"], Value::Null);
                assert_eq!(
                    report(
                        &teacher,
                        "personal",
                        None,
                        "all",
                        "Hidden analytics cohort",
                        1,
                        &until
                    )
                    .await?["courses"]
                        .as_array()
                        .map(Vec::len),
                    Some(0)
                );
                let staff = report(
                    &manager,
                    "staff",
                    None,
                    "all",
                    "Hidden analytics cohort",
                    1,
                    &until,
                )
                .await?;
                assert_eq!(staff["courses"][0]["id"], upcoming);
                assert_eq!(
                    staff["courses"][0]["organisation"],
                    "Fictional analytics academy"
                );
            }

            let teacher_report = report(&teacher, "personal", None, "all", "", 1, &until).await?;
            let teacher_course_ids: Vec<&str> = teacher_report["courses"]
                .as_array()
                .ok_or_else(|| QaError::new("teacher courses array"))?
                .iter()
                .filter_map(|c| c["id"].as_str())
                .collect();
            assert_eq!(teacher_course_ids, vec![upcoming.as_str()]);
            assert_eq!(
                report(&manager, "staff", None, "all", "", 1, &until).await?["totals"]["courses"],
                if edition == "internal" { 2 } else { 3 }
            );
            assert_eq!(
                report(&admin, "staff", Some(&org), "all", "", 1, &until).await?["totals"]
                    ["courses"],
                2
            );

            // Reuse the previously withdrawn fixture as the third eligible learner.
            // Assessment facts deliberately include stale revisions and private text.
            let scores = [(&learner, 90_i64), (&second, 60_i64), (&withdrawn, 75_i64)];
            let quiz_attempts: Vec<String> = (0..scores.len()).map(|_| random_uuid()).collect();
            let assignment = random_uuid();
            let submissions: Vec<String> = (0..scores.len()).map(|_| random_uuid()).collect();
            let framework = random_uuid();
            let competency = random_uuid();
            let level = random_uuid();

            let quiz_values = scores
                .iter()
                .enumerate()
                .map(|(index, (id, score))| {
                    format!(
                        "({},{},1,{},{},'[\"Private quiz answer\"]',{},{})",
                        q(&quiz_attempts[index]),
                        q(&finished),
                        q(id),
                        q(&random_uuid()),
                        score,
                        *score >= 70
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let revision_values = scores
                .iter()
                .enumerate()
                .map(|(index, (id, score))| {
                    format!(
                        "({},{},1,{},1,{},{},1,{},null)",
                        q(&finished),
                        q(id),
                        q(&quiz_attempts[index]),
                        score,
                        *score >= 70,
                        score
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let submission_values = scores
                .iter()
                .enumerate()
                .map(|(index, (id, _))| {
                    format!(
                        "({},{},1,{},1,'Private submission filename')",
                        q(&submissions[index]),
                        q(&assignment),
                        q(id)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let review_values = submissions
                .iter()
                .map(|id| {
                    format!(
                        "({},1,'released','[]','Private feedback','Private staff assessment')",
                        q(id)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let decision_values = scores
                .iter()
                .enumerate()
                .map(|(index, (id, _))| {
                    format!(
                        "({},2,{},{},1,{},'Private competency evidence',{},{})",
                        q(&finished),
                        q(id),
                        q(&competency),
                        q(&level),
                        q(&quiz_attempts[index]),
                        q(&admin)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "
      begin;
      update public.course_enrolments set status = 'enrolled'
        where course_run_id = {} and user_id = {};
      insert into private.course_quiz_versions(run_id,version,questions,pass_percent,max_attempts,published)
        values ({},1,'[]',70,4,true);
      insert into private.course_quiz_attempts(id,run_id,quiz_version,user_id,request_id,answers,score,passed)
        values {quiz_values},
          ({}, {},1,{},{},'[]',40,false);
      insert into private.course_gradebook_policies(run_id,version,scheme,bands)
        values({},1,'percentage','[]');
      insert into private.course_gradebook_revisions
        (run_id,user_id,revision,attempt_id,quiz_version,source_score,source_passed,policy_version,grade_percent,correction_reason)
        values {revision_values},
          ({},{},2,{},1,90,true,1,84,'Private grade correction');
      insert into private.course_assignments(id,run_id,current_version,published_version)
        values ({},{},1,1);
      insert into private.course_assignment_definitions(assignment_id,version,title,instructions,due_at,max_attempts,rubric)
        values ({},1,'Private assignment title','Private instructions',now()+interval '1 day',2,'[]');
      insert into private.course_assignment_attempts(id,assignment_id,assignment_version,user_id,attempt_no,file_name)
        values {submission_values};
      insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)
        values {review_values},
          ({},2,'draft','[]','Private draft','Private moderation');
      insert into private.lms_competency_frameworks(id,organisation_id,revision)
        values ({},{},1);
      insert into private.lms_competency_framework_revisions(framework_id,revision,content,created_by)
        values ({},1,'{{\"title\":\"Private competency framework\"}}',{});
      insert into private.lms_course_competency_pins(run_id,revision,framework_id,framework_revision,created_by)
        values ({},1,{},1,{}),({},2,{},1,{});
      insert into private.lms_competency_decisions
        (run_id,pin_revision,user_id,competency_id,revision,level_id,evidence_note,quiz_attempt_id,created_by)
        values {decision_values},
          ({},1,{},{},1,{},'Private older pin',null,{}),
          ({},2,{},{},2,{},'Private revised decision',null,{});
      commit;
    ",
                q(&finished),
                q(&withdrawn),
                q(&finished),
                q(&random_uuid()),
                q(&finished),
                q(&learner),
                q(&random_uuid()),
                q(&finished),
                q(&finished),
                q(&learner),
                q(&quiz_attempts[0]),
                q(&assignment),
                q(&finished),
                q(&assignment),
                q(&submissions[0]),
                q(&framework),
                q(&org),
                q(&framework),
                q(&admin),
                q(&finished),
                q(&framework),
                q(&admin),
                q(&finished),
                q(&framework),
                q(&admin),
                q(&finished),
                q(&learner),
                q(&random_uuid()),
                q(&level),
                q(&admin),
                q(&finished),
                q(&learner),
                q(&competency),
                q(&level),
                q(&admin),
            ))
            .await?;

            let assessment = report(&manager, "staff", Some(&org), "all", "100%", 1, &until)
                .await?["assessment"]
                .clone();
            assert_eq!(
                assessment,
                json!({
                    "metric_version": 1,
                    "minimum_learner_count": 3,
                    "courses": [
                        {
                            "course_id": finished,
                            "quiz_learners": 3,
                            "quiz_attempts": 4,
                            "quiz_passes": 2,
                            "quiz_best_average": 75.0,
                            "published_grades": 3,
                            "published_grade_average": 73.0,
                            "submission_learners": 3,
                            "submission_attempts": 3,
                            "released_reviews": 3,
                            "competency_learners": 3,
                            "competency_decisions": 3,
                        },
                    ],
                })
            );
            let assessment_wire = serde_json::to_string(&assessment)?;
            let mut secrets: Vec<&str> = Vec::new();
            for (id, _) in scores {
                secrets.push(id.as_str());
            }
            for id in &quiz_attempts {
                secrets.push(id.as_str());
            }
            secrets.push(&framework);
            secrets.push(&competency);
            secrets.push(&level);
            for id in &submissions {
                secrets.push(id.as_str());
            }
            secrets.push("Private");
            secrets.push("file_name");
            secrets.push("evidence");
            for secret in secrets {
                assert!(
                    !assessment_wire.contains(secret),
                    "assessment payload leaked secret {secret}"
                );
            }

            let staff_upcoming = report(&teacher, "personal", None, "all", "", 1, &until).await?
                ["assessment"]
                .clone();
            assert_eq!(staff_upcoming["courses"][0]["course_id"], upcoming);
            assert_eq!(staff_upcoming["courses"][0]["quiz_attempts"], Value::Null);
            let company_scope =
                report(&company, "company", Some(&org), "all", "", 1, &until).await?;
            assert!(company_scope.get("assessment").is_none());
            assert_denied(report(&company, "staff", Some(&org), "all", "", 1, &until).await);

            // A labelled correction supersedes the old numeric grade. This measure
            // must redact independently when the remaining numeric sample falls below three.
            db.sql(&format!(
                "
      insert into private.course_gradebook_policies(run_id,version,scheme,bands)
        values({},2,'bands','[{{\"minimum\":0,\"label\":\"In development\"}},{{\"minimum\":70,\"label\":\"Competent\"}}]');
      insert into private.course_gradebook_revisions
        (run_id,user_id,revision,attempt_id,quiz_version,source_score,source_passed,policy_version,grade_label,correction_reason)
        values({},{},3,{},1,90,true,2,'Competent','Released labelled scale');
      insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)
        values ({},3,'revision_requested','[]','Private revision request','Private note');
    ",
                q(&finished),
                q(&finished),
                q(&learner),
                q(&quiz_attempts[0]),
                q(&submissions[0]),
            ))
            .await?;

            let mixed = report(&manager, "staff", Some(&org), "all", "100%", 1, &until).await?
                ["assessment"]["courses"][0]
                .clone();
            assert_eq!(mixed["published_grades"], 3);
            assert_eq!(mixed["published_grade_average"], Value::Null);
            assert_eq!(mixed["submission_attempts"], 3);
            assert_eq!(mixed["released_reviews"], Value::Null);
            assert_eq!(mixed["quiz_best_average"].as_f64(), Some(75.0));

            // The same credible facts become inadmissible as soon as a current
            // participant leaves. There must be no small-cohort totals or inference via
            // direct repeated search of a single course.
            db.sql(&format!(
                "update public.course_enrolments set status='removed'
      where course_run_id={} and user_id={}",
                q(&finished),
                q(&withdrawn),
            ))
            .await?;
            let suppressed = report(&manager, "staff", Some(&org), "all", "100%", 1, &until)
                .await?["assessment"]["courses"][0]
                .clone();
            assert_eq!(suppressed["course_id"], finished);
            let suppressed_map = suppressed
                .as_object()
                .ok_or_else(|| QaError::new("suppressed course must be object"))?;
            for (key, value) in suppressed_map {
                if key != "course_id" {
                    assert_eq!(*value, Value::Null, "expected {key} to be null");
                }
            }

            assert_denied(report(&foreign, "company", Some(&org), "all", "", 1, &until).await);
            assert_denied(report(&company, "company", Some(&other), "all", "", 1, &until).await);
            assert_denied(report(&learner, "staff", None, "all", "", 1, &until).await);
            assert_denied(report(&learner, "personal", None, "all", "", 1, &until).await);
            assert_denied(report(&teacher, "personal", Some(&org), "all", "", 1, &until).await);
            assert_denied(
                db.sql("begin; set local role anon; select public.learning_analytics_access(); commit")
                    .await,
            );

            rpc(
                &db,
                &company,
                "set_company_lecturer_block",
                &[
                    SqlArg::Str(&org),
                    SqlArg::Str(&teacher),
                    SqlArg::Bool(true),
                    SqlArg::Int(0),
                ],
            )
            .await?;
            assert_eq!(
                report(&teacher, "personal", None, "all", "", 1, &until).await?["totals"]
                    ["courses"],
                0
            );
            assert_eq!(
                report(&company, "company", Some(&org), "all", "", 1, &until).await?["totals"]
                    ["courses"],
                2
            );
            rpc(
                &db,
                &manager,
                "set_company_lecturer_block",
                &[
                    SqlArg::Str(&org),
                    SqlArg::Str(&teacher),
                    SqlArg::Bool(false),
                    SqlArg::Int(1),
                ],
            )
            .await?;
            assert_eq!(
                report(&teacher, "personal", None, "all", "", 1, &until).await?["totals"]
                    ["courses"],
                1
            );

            db.sql(&format!(
                "
      insert into public.course_runs(template_id,organisation_id,published)
        select {},{},false from generate_series(1,26);
    ",
                q(&template),
                q(&org),
            ))
            .await?;
            let first_page =
                report(&company, "company", Some(&org), "draft", "", 1, &until).await?;
            let second_page =
                report(&company, "company", Some(&org), "draft", "", 2, &until).await?;
            let first_courses = first_page["courses"]
                .as_array()
                .ok_or_else(|| QaError::new("first_page courses"))?;
            let second_courses = second_page["courses"]
                .as_array()
                .ok_or_else(|| QaError::new("second_page courses"))?;
            assert_eq!(first_courses.len(), 25);
            assert_eq!(second_courses.len(), 1);
            assert_eq!(second_page["totals"]["courses"], 26);
            let distinct_drafts: HashSet<&str> = first_courses
                .iter()
                .chain(second_courses.iter())
                .filter_map(|c| c["id"].as_str())
                .collect();
            assert_eq!(distinct_drafts.len(), 26);

            db.sql(&format!(
                "
      delete from public.course_runs where organisation_id={} and not published;
      update public.course_runs set archived_at=now() where id={};
    ",
                q(&org),
                q(&finished),
            ))
            .await?;
            assert_eq!(
                report(&admin, "staff", Some(&org), "archived", "", 1, &until).await?["courses"][0]
                    ["id"],
                finished
            );
            assert_eq!(
                report(&company, "company", Some(&org), "archived", "", 1, &until).await?["totals"]
                    ["courses"],
                0
            );
            db.sql(&format!(
                "update public.course_runs set archived_at=null where id={}",
                q(&finished),
            ))
            .await?;
            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={}",
                q(&company),
            ))
            .await?;
            assert_denied(report(&company, "company", Some(&org), "all", "", 1, &until).await);

            if edition == "internal" {
                let req_id = random_uuid();
                rpc(
                    &db,
                    &admin,
                    "set_company_premium",
                    &[
                        SqlArg::Str(&org),
                        SqlArg::Bool(false),
                        SqlArg::Int(1),
                        SqlArg::Str(&req_id),
                    ],
                )
                .await?;
                assert_eq!(
                    report(&manager, "staff", None, "all", "", 1, &until).await?["totals"]
                        ["courses"],
                    0
                );
            } else {
                let mut grace = terms.clone();
                grace.issued_at = day(-3.0)?;
                grace.starts_at = day(-3.0)?;
                grace.expires_at = day(-1.0)?;
                grace.grace_until = day(3.0)?;
                let grace_json = serde_json::to_string(&grace)?;
                db.sql(&format!(
                    "select private.apply_verified_installation_licence({}::jsonb)",
                    q(&grace_json),
                ))
                .await?;
                assert_eq!(
                    report(&admin, "staff", Some(&org), "all", "", 1, &until).await?["totals"]
                        ["courses"],
                    2
                );

                let mut expired = grace;
                expired.issued_at = day(-2.0)?;
                expired.starts_at = day(-2.0)?;
                expired.grace_until = day(-0.1)?;
                let expired_json = serde_json::to_string(&expired)?;
                db.sql(&format!(
                    "select private.apply_verified_installation_licence({}::jsonb)",
                    q(&expired_json),
                ))
                .await?;
                let blocked = match report(&admin, "staff", Some(&org), "all", "", 1, &until).await
                {
                    Ok(val) => Some(val),
                    Err(err) => {
                        assert!(err.matches("42501"), "expected 42501, got {err}");
                        None
                    }
                };
                let blocked_courses = blocked
                    .as_ref()
                    .and_then(|v| v["totals"]["courses"].as_i64())
                    .unwrap_or(0);
                assert_eq!(blocked_courses, 0);
            }

            println!(
                "PASS {edition} learning analytics totals, verified attendance, role scopes, filters and entitlement changes"
            );
            Ok(())
        })
        .await
        .expect("db_learning_analytics failed");
    }
}
