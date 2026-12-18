//! Ported from `scripts/course-preparation-db-tests.mjs`.
//! Exercise date-based readiness, exact company access and the personal admin waiver.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn find_check<'a>(course: &'a Value, code: &str) -> Option<&'a Value> {
    course["checks"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["code"] == code))
}

#[tokio::test]
async fn db_course_preparation() {
    if !qa::require_portal_test_mode("db_course_preparation") {
        return;
    }

    with_default_test_database("course_preparation", |db: std::sync::Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let staff = random_uuid();
        let teacher = random_uuid();
        let client = random_uuid();
        let foreign_client = random_uuid();
        let company = random_uuid();
        let foreign_company = random_uuid();
        let run = random_uuid();
        let template = random_uuid();
        let job = random_uuid();
        let topic = random_uuid();
        let first = random_uuid();
        let second = random_uuid();

        let accounts = [&admin, &staff, &teacher, &client, &foreign_client];
        let account_values = accounts
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
    {account_values};
    insert into public.user_roles(user_id,role) values
      ({admin},'admin'),({admin},'lecturer'),({staff},'management'),
      ({teacher},'lecturer'),({client},'client'),({foreign_client},'client');
    insert into public.organisations(id,name) values ({company},'Fixture company'),({foreign_company},'Foreign company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values ({client},{company}),({foreign_client},{foreign_company});
    insert into private.company_premium_settings(organisation_id,enabled) values ({company},true);
    insert into public.topics(id,label_de,label_en,kind) values ({topic},'Fiktive Expertise','Fictional expertise','topic');
    insert into public.course_templates(id,title) values ({template},'Fixture training');
    insert into public.course_runs(id,template_id,organisation_id,delivery_type,time_zone,venue)
      values ({run},{template},{company},'online','Australia/Brisbane','https://legacy.example.invalid/join');
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values ({first},{run},'2040-01-01T23:00Z','2040-01-02T01:00Z'),
        ({second},{run},'2040-01-03T23:00Z','2040-01-04T01:00Z');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
      values ({job},{run},'Fixture offer','Fixture company','online','published',100,'EUR','fixed_total',100,'Terms',true);
    insert into public.job_requirements(job_id,topic_id) values ({job},{topic});
    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
      select {job},id,starts_at,ends_at from public.course_sessions where course_run_id={run};
  ",
            admin = q(&admin),
            staff = q(&staff),
            teacher = q(&teacher),
            client = q(&client),
            foreign_client = q(&foreign_client),
            company = q(&company),
            foreign_company = q(&foreign_company),
            topic = q(&topic),
            template = q(&template),
            run = q(&run),
            first = q(&first),
            second = q(&second),
            job = q(&job),
        ))
        .await?;

        let call = |who: &str, expression: String| {
            let db = db.clone();
            let who = who.to_owned();
            async move {
                db.actor_json(&who, &format!("select to_jsonb(public.{expression})::text"))
                    .await
            }
        };
        let readiness = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                let arr = db
                    .actor_json(
                        &who,
                        &format!("select to_jsonb(public.course_readiness({}))::text", q(&run)),
                    )
                    .await?;
                arr.as_array()
                    .and_then(|items| items.first())
                    .cloned()
                    .ok_or_else(|| QaError::new("course_readiness returned empty array"))
            }
        };
        let claim = |who: &str| {
            call(
                who,
                format!("claim_job({},{},1)", q(&job), q(&random_uuid())),
            )
        };

        assert_eq!(claim(&teacher).await?["status"], "prerequisite_missing");
        assert_eq!(claim(&admin).await?["status"], "confirmed");

        let state = readiness(&staff).await?;
        let state_codes: Vec<&str> = state["checks"]
            .as_array()
            .expect("checks array")
            .iter()
            .map(|item| item["code"].as_str().expect("check code"))
            .collect();
        assert_eq!(
            state_codes,
            vec![
                "exam",
                "teaching_outline",
                "delivery",
                "instructions",
                "sessions",
                "contact",
                "access"
            ]
        );
        assert_eq!(
            find_check(&state, "delivery").expect("delivery check")["responsible"],
            "company"
        );
        assert_eq!(
            find_check(&state, "exam").expect("exam check")["complete"],
            false
        );
        assert_eq!(state["exam_decision"]["state"], "undecided");
        assert!(state.get("exam_preparation").is_none());
        assert_eq!(
            find_check(&state, "sessions").expect("sessions check")["complete"],
            false
        );
        assert_eq!(
            find_check(&state, "contact").expect("contact check")["complete"],
            false
        );

        let own_company = readiness(&client).await?;
        let own_company_codes: Vec<&str> = own_company["checks"]
            .as_array()
            .expect("checks array")
            .iter()
            .map(|item| item["code"].as_str().expect("check code"))
            .collect();
        assert_eq!(own_company_codes, vec!["delivery", "contact"]);
        assert_eq!(own_company["lecturers"], json!([]));
        assert!(own_company.get("teaching_outlines").is_none());
        assert!(own_company.get("exam_decision").is_none());
        assert_eq!(own_company["settings"]["instructions"], "");

        let err = readiness(&foreign_client)
            .await
            .expect_err("expected 42501 for foreign client");
        assert!(err.matches("42501"), "{err}");

        let company_contact = random_uuid();
        db.sql(&format!(
            "insert into public.organisation_contacts(id,organisation_id,name,email,phone)
    values ({},{},'Fictional support','missing-at','++123')",
            q(&company_contact),
            q(&company),
        ))
        .await?;
        // Explicit choices without a reachable channel may display by name but do
        // not complete the shared contact check for management or for the company.
        call(
            &staff,
            format!(
                "save_company_dispatch_settings({},{})",
                q(&company),
                q(&company_contact)
            ),
        )
        .await?;
        assert_eq!(
            find_check(&readiness(&staff).await?, "contact").expect("contact check")["complete"],
            false
        );
        assert_eq!(
            find_check(&readiness(&client).await?, "contact").expect("contact check")["complete"],
            false
        );
        db.sql(&format!(
            "update public.organisation_contacts set phone='+49 (30) 123456' where id={}",
            q(&company_contact)
        ))
        .await?;
        assert_eq!(
            find_check(&readiness(&staff).await?, "contact").expect("contact check")["complete"],
            true
        );
        assert_eq!(
            find_check(&readiness(&client).await?, "contact").expect("contact check")["complete"],
            true
        );

        let access = readiness(&admin).await?["access_checks"][0].clone();
        let access_key = access["access_key"]
            .as_str()
            .expect("access_key string")
            .to_owned();
        let confirm_access = |who: &str, key: &str, prepared: bool| {
            call(
                who,
                format!("set_course_access_prepared({},{},{prepared})", q(&run), q(key)),
            )
        };
        let err = confirm_access(&teacher, &access_key, true)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = confirm_access(&admin, &"0".repeat(32), true)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(confirm_access(&admin, &access_key, true).await?, run);
        assert_eq!(
            find_check(&readiness(&staff).await?, "access").expect("access check")["complete"],
            true
        );

        let planning = call(&staff, format!("course_start_planning({})", q(&run))).await?;
        assert_eq!(
            planning["items"][0]["responsible"],
            state["prepared_days"][0]["display_name"]
        );
        assert_eq!(
            find_check(&state, "instructions").expect("instructions check")["complete"],
            false
        );
        let prepared_days: Vec<&str> = state["prepared_days"]
            .as_array()
            .expect("prepared_days array")
            .iter()
            .map(|d| d["day"].as_str().expect("day string"))
            .collect();
        assert_eq!(prepared_days, vec!["2040-01-02", "2040-01-04"]);

        let day = state["prepared_days"][0].clone();
        let next = state["prepared_days"][1].clone();
        let confirm = |who: &str, date: &Value, fingerprint: Option<&str>| {
            let fp = fingerprint.unwrap_or_else(|| {
                date["schedule_key"]
                    .as_str()
                    .expect("schedule_key string")
            });
            let d = date["day"].as_str().expect("day string");
            call(
                who,
                format!("mark_course_day_prepared({},{},{})", q(&run), q(d), q(fp)),
            )
        };
        let err = confirm(&teacher, &day, None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = confirm(&admin, &day, Some(&"a".repeat(32)))
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(confirm(&admin, &day, None).await?, day["day"]);
        assert_eq!(confirm(&admin, &day, None).await?, day["day"]);
        assert_eq!(
            find_check(&readiness(&staff).await?, "instructions").expect("instructions check")
                ["complete"],
            false
        );
        assert_eq!(confirm(&admin, &next, None).await?, next["day"]);
        assert_eq!(
            find_check(&readiness(&staff).await?, "instructions").expect("instructions check")
                ["complete"],
            true
        );

        db.sql(&format!(
            "update public.assignment_sessions set ends_at=ends_at+interval '5 minutes'
    where claim_id in (select id from public.job_claims where job_id={})
      and starts_at='2040-01-01T23:00Z';",
            q(&job)
        ))
        .await?;
        let revised = readiness(&staff).await?;
        let revised_prepared: Vec<bool> = revised["prepared_days"]
            .as_array()
            .expect("prepared_days array")
            .iter()
            .map(|d| d["prepared"].as_bool().expect("prepared bool"))
            .collect();
        assert_eq!(revised_prepared, vec![false, true]);
        let err = confirm(&admin, &day, None)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(
            confirm(&admin, &revised["prepared_days"][0], None).await?,
            day["day"]
        );
        assert_eq!(
            find_check(&readiness(&staff).await?, "access").expect("access check")["complete"],
            false
        );
        let err = confirm_access(&admin, &access_key, true)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let reviewed_access = readiness(&admin).await?["access_checks"][0].clone();
        let reviewed_key = reviewed_access["access_key"]
            .as_str()
            .expect("access_key string")
            .to_owned();
        assert_eq!(confirm_access(&admin, &reviewed_key, true).await?, run);
        assert_eq!(confirm_access(&admin, &reviewed_key, false).await?, run);
        assert_eq!(
            find_check(&readiness(&staff).await?, "access").expect("access check")["complete"],
            false
        );

        // Reconfirmed identical decisions remain idempotent in the management Log.
        confirm_access(&admin, &reviewed_key, false).await?;
        let preparation_log = call(&staff, "admin_audit_events()".to_owned()).await?;
        let log_for_course: Vec<&Value> = preparation_log["items"]
            .as_array()
            .expect("audit items array")
            .iter()
            .filter(|item| item["resource_id"] == run)
            .collect();
        assert_eq!(
            log_for_course
                .iter()
                .filter(|item| item["action"] == "course.preparation.day_confirmed")
                .count(),
            3
        );
        assert_eq!(
            log_for_course
                .iter()
                .filter(|item| item["action"] == "course.preparation.access_confirmed")
                .count(),
            2
        );
        assert_eq!(
            log_for_course
                .iter()
                .filter(|item| item["action"] == "course.preparation.access_reopened")
                .count(),
            1
        );
        assert!(!serde_json::to_string(&log_for_course)?.contains(&reviewed_key));
        let err = call(&client, "admin_audit_events()".to_owned())
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let settings = json!({
            "materials_required": false,
            "customer_required": true,
            "contact_required": true,
            "agreement_required": true,
            "instructions_required": false,
            "instructions": "",
            "meeting_url": "",
            "preparation_deadline": null,
        });
        let save_materials = |who: &str| {
            call(
                who,
                format!(
                    "save_readiness_settings({},\n    {}::jsonb,0,{})",
                    q(&run),
                    q(&settings.to_string()),
                    q(&random_uuid())
                ),
            )
        };
        let err = save_materials(&client).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        save_materials(&staff).await?;
        assert!(find_check(&readiness(&staff).await?, "materials").is_none());

        let no_exam = |who: &str, version: i64| {
            call(
                who,
                format!("confirm_course_without_exam({},{version})", q(&run)),
            )
        };
        for unauthorised in [&teacher, &client, &foreign_client] {
            let err = no_exam(unauthorised, 0)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        assert_eq!(no_exam(&admin, 0).await?, 1);
        assert_eq!(no_exam(&admin, 0).await?, 1);
        assert_eq!(
            readiness(&staff).await?["exam_decision"]["state"],
            "none"
        );
        assert_eq!(
            find_check(&readiness(&staff).await?, "exam").expect("exam check")["complete"],
            true
        );

        db.sql(&format!(
            "update private.course_exam_settings set required=true,version=2 where run_id={}",
            q(&run)
        ))
        .await?;
        assert_eq!(
            readiness(&staff).await?["exam_decision"]["state"],
            "required"
        );
        assert_eq!(
            find_check(&readiness(&staff).await?, "exam").expect("exam check")["complete"],
            false
        );
        let err = no_exam(&staff, 2).await.expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(
            call(&admin, format!("mark_course_exam_prepared({},2)", q(&run))).await?,
            2
        );
        assert_eq!(
            find_check(&readiness(&staff).await?, "exam").expect("exam check")["complete"],
            false
        );

        db.sql(&format!(
            "insert into private.course_timed_exams(run_id,title,visible_from,starts_at,ends_at,pass_percent)
    values ({},'Fictional exam',now(),now()+interval '1 hour',now()+interval '2 hours',50)",
            q(&run)
        ))
        .await?;
        assert_eq!(
            readiness(&staff).await?["exam_decision"]["state"],
            "prepared"
        );
        assert_eq!(
            find_check(&readiness(&staff).await?, "exam").expect("exam check")["complete"],
            true
        );

        db.sql(&format!(
            "delete from private.course_timed_exams where run_id={0};
    update private.course_exam_settings set required=false,version=3 where run_id={0}",
            q(&run)
        ))
        .await?;
        assert_eq!(
            readiness(&staff).await?["exam_decision"]["state"],
            "undecided"
        );
        let err = no_exam(&staff, 1).await.expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(no_exam(&staff, 3).await?, 4);

        let save_company_platform = |who: &str, version: i64| {
            call(
                who,
                format!("set_course_company_platform({},{version})", q(&run)),
            )
        };
        let err = save_company_platform(&foreign_client, 0)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let selected = save_company_platform(&client, 0).await?;
        assert_eq!(
            selected,
            json!({
                "url": null,
                "version": 1,
                "can_edit": true,
                "company_platform": true,
            })
        );
        let workspace = call(&client, format!("course_workspace({})", q(&run))).await?;
        assert_eq!(workspace["meeting_link"]["company_platform"], true);
        let own_platform = readiness(&staff).await?;
        assert_eq!(own_platform["company_platform"], true);
        assert_eq!(own_platform["meeting_url"], "");
        assert_eq!(
            find_check(&own_platform, "delivery").expect("delivery check")["complete"],
            true
        );
        let err = save_company_platform(&client, 0)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        call(
            &staff,
            format!(
                "set_course_meeting_link({},'https://example.invalid/join',1)",
                q(&run)
            ),
        )
        .await?;
        assert_eq!(readiness(&staff).await?["company_platform"], false);

        println!(
            "PASS personal admin waiver, daily actor-scoped readiness, and versioned same-company meeting mode"
        );
        Ok(())
    })
    .await
    .expect("db_course_preparation failed");
}
