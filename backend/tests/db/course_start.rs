//! Ported from `scripts/course-start-db-tests.mjs`.
//! Verify course-start requirements, versioned responsibility and alert routing in isolated PostgreSQL.

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn plan(db: &TestDatabase, who: &str, run: Option<&str>) -> Result<Value, QaError> {
    let run_arg = run.map(q).unwrap_or_else(|| "null".to_owned());
    db.actor_json(
        who,
        &format!("select public.course_start_planning({run_arg})"),
    )
    .await
}

async fn save(
    db: &TestDatabase,
    who: &str,
    course: &str,
    responsible: &str,
    delegate: &str,
    version: i64,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.set_course_start_responsibility(\n          {},{},{},{version})",
            q(course),
            q(responsible),
            q(delegate),
        ),
    )
    .await
}

#[tokio::test]
async fn db_course_start() {
    if !qa::require_portal_test_mode("db_course_start") {
        return;
    }

    with_default_test_database("course_start", |db| async move {
        let owner = random_uuid();
        let backup = random_uuid();
        let outsider = random_uuid();
        let course = random_uuid();
        let template = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values\n      ({},'owner@example.invalid'),({},'backup@example.invalid'),\n      ({},'outsider@example.invalid');\n      insert into public.user_roles(user_id,role) values\n      ({},'admin'),({},'management'),({},'lecturer');\n      insert into public.course_templates(id,title) values ({},'Fictional start');\n      insert into public.course_runs(id,template_id,published) values ({},{},true);\n      insert into public.course_sessions(course_run_id,starts_at,ends_at) values\n      ({},now()+interval '36 hours',now()+interval '38 hours');",
            q(&owner),
            q(&backup),
            q(&outsider),
            q(&owner),
            q(&backup),
            q(&outsider),
            q(&template),
            q(&course),
            q(&template),
            q(&course),
        ))
        .await?;

        let pending = plan(&db, &owner, None).await?["items"][0].clone();
        assert_eq!(pending["status"], "pending");
        assert_eq!(pending["version"], 0);
        assert_eq!(
            pending["missing"],
            serde_json::json!(["exam", "delivery", "sessions"])
        );
        let outsider_plan_err = plan(&db, &outsider, Some(&course))
            .await
            .expect_err("expected 42501 for outsider course_start_planning");
        assert!(outsider_plan_err.matches("42501"), "{outsider_plan_err}");

        // Staff can record an explicit no-exam decision before a lecturer is assigned.
        let confirm_no_exam = |who: String| {
            let db = db.clone();
            let course = course.clone();
            async move {
                db.actor(
                    &who,
                    &format!("select public.confirm_course_without_exam({},0)", q(&course)),
                )
                .await
            }
        };
        let outsider_confirm_err = confirm_no_exam(outsider.clone())
            .await
            .expect_err("expected 42501 for outsider confirm_course_without_exam");
        assert!(
            outsider_confirm_err.matches("42501"),
            "{outsider_confirm_err}"
        );
        assert_eq!(confirm_no_exam(owner.clone()).await?, "1");

        let without_exam = plan(&db, &owner, Some(&course)).await?["items"][0].clone();
        assert_eq!(without_exam["status"], "pending");
        assert_eq!(
            without_exam["missing"],
            serde_json::json!(["delivery", "sessions"])
        );

        let outsider_save_err = save(&db, &outsider, &course, &owner, &backup, 0)
            .await
            .expect_err("expected 42501 for outsider save");
        assert!(outsider_save_err.matches("42501"), "{outsider_save_err}");

        let invalid_resp_err = save(&db, &owner, &course, &outsider, &backup, 0)
            .await
            .expect_err("expected 22023 for lecturer responsible_id");
        assert!(invalid_resp_err.matches("22023"), "{invalid_resp_err}");

        assert_eq!(save(&db, &owner, &course, &owner, &backup, 0).await?, "1");
        assert_eq!(save(&db, &owner, &course, &owner, &backup, 0).await?, "1");

        let conflict_err = save(&db, &owner, &course, &backup, &owner, 0)
            .await
            .expect_err("expected 40001 on stale version");
        assert!(conflict_err.matches("40001"), "{conflict_err}");

        assert_eq!(
            plan(&db, &backup, Some(&course)).await?["items"][0]["responsible_id"],
            owner
        );
        assert_eq!(db.sql("select private.send_course_start_alerts()").await?, "1");
        assert_eq!(db.sql("select private.send_course_start_alerts()").await?, "0");
        assert_eq!(
            db.sql("select user_id from public.notifications where kind='course_start_due'")
                .await?,
            owner
        );

        db.sql(&format!(
            "update public.course_sessions set starts_at=now()+interval '20 hours',\n      ends_at=now()+interval '22 hours' where course_run_id={}",
            q(&course)
        ))
        .await?;
        assert_eq!(
            plan(&db, &owner, Some(&course)).await?["items"][0]["status"],
            "overdue"
        );
        assert_eq!(db.sql("select private.send_course_start_alerts()").await?, "1");
        assert_eq!(db.sql("select private.send_course_start_alerts()").await?, "0");
        let notice = db
            .sql(&format!(
                "select resource_id from public.notifications\n      where kind='course_start_escalated' and user_id={}",
                q(&backup)
            ))
            .await?;
        assert!(!notice.is_empty(), "expected course_start_escalated notice");

        let inbox = db
            .actor_json(&backup, "select public.notification_inbox()")
            .await?;
        let inbox_json = serde_json::to_string(&inbox)?;
        assert!(
            inbox_json.contains(&format!("/readiness/{course}")),
            "expected /readiness/{course} in inbox: {inbox_json}"
        );

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&backup)
        ))
        .await?;
        let inactive_plan_err = plan(&db, &backup, Some(&course))
            .await
            .expect_err("expected 42501 for deactivated backup");
        assert!(inactive_plan_err.matches("42501"), "{inactive_plan_err}");

        let inactive_delegate_err = save(&db, &owner, &course, &owner, &backup, 1)
            .await
            .expect_err("expected 22023 for deactivated delegate");
        assert!(
            inactive_delegate_err.matches("22023"),
            "{inactive_delegate_err}"
        );

        let unowned = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,published)\n      values ({},{},true);\n      insert into public.course_sessions(course_run_id,starts_at,ends_at)\n      values ({},now()+interval '19 hours',now()+interval '21 hours');",
            q(&unowned),
            q(&template),
            q(&unowned),
        ))
        .await?;
        assert_eq!(db.sql("select private.send_course_start_alerts()").await?, "1");
        assert_eq!(
            db.sql(&format!(
                "select notice.user_id from public.notifications notice\n      join private.course_start_alerts alert on alert.id=notice.resource_id\n      where alert.course_run_id={} and notice.kind='course_start_escalated'",
                q(&unowned)
            ))
            .await?,
            owner
        );
        assert_eq!(
            plan(&db, &owner, Some(&unowned)).await?["items"][0]["version"],
            0
        );
        assert_eq!(
            db.sql("select has_function_privilege('authenticated','private.send_course_start_alerts()','EXECUTE')")
                .await?,
            "f"
        );

        // Recently completed courses must leave space for the outstanding starts.
        // Populate real scheduling and preparation records for 100 finished runs.
        db.sql(&format!(
            "\n      create temporary table completed_runs as\n        select gen_random_uuid() run_id, gen_random_uuid() job_id, gen_random_uuid() claim_id,\n          gen_random_uuid() session_id, now() - interval '22 hours' + n * interval '8 minutes' starts_at,\n          now() - interval '22 hours' + n * interval '8 minutes' + interval '5 minutes' ends_at\n        from generate_series(1,100) n;\n      insert into public.course_runs(id,template_id,published,delivery_type,venue)\n        select run_id,{template},true,'onsite','Fictional ready venue' from completed_runs;\n      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n        select session_id,run_id,starts_at,ends_at from completed_runs;\n      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,\n          amount,total_amount,currency,rate_unit,terms,created_by)\n        select job_id,run_id,'Fictional finished session','Fictional customer','onsite','filled',\n          'Fictional ready venue',100,100,'EUR','fixed_total','Fictional terms',{owner}\n        from completed_runs;\n      insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)\n        select job_id,session_id,starts_at,ends_at from completed_runs;\n      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,\n          rate_unit,total_amount,terms,terms_version)\n        select claim_id,job_id,{outsider},gen_random_uuid(),'confirmed',100,'EUR',\n          'fixed_total',100,'Fictional terms',1 from completed_runs;\n      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n        select claim_id,{outsider},starts_at,ends_at from completed_runs;\n      insert into private.course_exam_settings(run_id,required,version,without_exam_version)\n        select run_id,false,1,1 from completed_runs;\n      insert into private.course_readiness_settings(course_run_id,confirmed_schedule,\n          confirmed_staffing,confirmed_by,confirmed_at)\n        select run.run_id,private.readiness_schedule(run.run_id),staff.staffing_key,{owner},now()\n        from completed_runs run cross join lateral private.course_readiness_staffing(run.run_id) staff;\n      insert into private.course_prepared_days(course_run_id,lecturer_id,teaching_day,schedule_key)\n        select run.run_id,day.lecturer_id,day.teaching_day,day.schedule_key\n        from completed_runs run cross join lateral private.course_preparation_days(run.run_id) day;\n      insert into private.course_access_preparation(course_run_id,lecturer_id,access_key)\n        select run.run_id,{outsider},private.course_lecturer_access_key(\n          run.run_id,{outsider},private.course_readiness_delivery(run.run_id))\n        from completed_runs run;\n    ",
            template = q(&template),
            owner = q(&owner),
            outsider = q(&outsider),
        ))
        .await?;

        let finished = db
            .actor(
                &owner,
                "\n      select count(*) from public.course_runs run\n      where run.venue = 'Fictional ready venue'\n        and public.course_start_planning(run.id)->'items'->0->>'status' = 'ready'\n    ",
            )
            .await?;
        assert_eq!(finished, "100");

        let upcoming_val = plan(&db, &owner, None).await?;
        let upcoming = upcoming_val["items"]
            .as_array()
            .ok_or_else(|| QaError::new("course_start_planning items must be array"))?;
        assert!(
            upcoming
                .iter()
                .any(|item| item["id"].as_str() == Some(&unowned) && item["status"] == "overdue"),
            "expected unowned run in overdue upcoming items"
        );
        assert!(
            upcoming.iter().all(|item| item["status"] != "ready"),
            "expected no ready runs in upcoming items"
        );

        // The trigger accepts the default and other exact IANA names.
        let zone_fixture = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name,time_zone)\n      values({},'Fictional zone validation','Australia/Brisbane')",
            q(&zone_fixture)
        ))
        .await?;
        let bad_tz_err = db
            .sql(&format!(
                "update public.organisations set time_zone='europe/berlin'\n      where id={}",
                q(&zone_fixture)
            ))
            .await
            .expect_err("expected 22023 on invalid time_zone casing");
        assert!(bad_tz_err.matches("22023"), "{bad_tz_err}");

        println!(
            "PASS Course start planning uses current requirements and staff; overdue alerts route once to current backup"
        );
        Ok(())
    })
    .await
    .expect("db_course_start failed");
}
