//! Ported from `scripts/course-closeout-db-tests.mjs`.
//! Verifies closeout evidence detection, named follow-up assignment, atomicity, and retry safety.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(code),
        "expected error matching '{code}', got {err}"
    );
}

#[tokio::test]
async fn db_course_closeout() {
    if !qa::require_portal_test_mode("db_course_closeout") {
        return;
    }

    with_default_test_database("course_closeout", |db| async move {
        let admin = random_uuid();
        let staff = random_uuid();
        let learner = random_uuid();
        let organisation = random_uuid();
        let course = random_uuid();
        let template = random_uuid();
        let session = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      ({},'closeout-admin@example.invalid',now()),
      ({},'closeout-manager@example.invalid',now()),
      ({},'closeout-learner@example.invalid',now());
      insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'management'),({},'participant');
      insert into public.organisations(id,name) values ({},'Fictional Academy');
      insert into public.course_templates(id,title) values ({},'Fictional closeout');
      insert into public.course_runs(id,template_id,organisation_id,published)
      values ({},{},{},true);",
            q(&admin),
            q(&staff),
            q(&learner),
            q(&admin),
            q(&staff),
            q(&learner),
            q(&organisation),
            q(&template),
            q(&course),
            q(&template),
            q(&organisation),
        ))
        .await?;

        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium({},true,0,{})",
                q(&organisation),
                q(&random_uuid()),
            ),
        )
        .await?;

        db.sql(&format!(
            "insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values ({},{},now()-interval '5 days',now()-interval '4 days');
      insert into public.course_enrolments(course_run_id,user_id,enrolled_by)
      values ({},{},{});
      insert into private.course_submission_settings values({},true);
      insert into private.course_timed_exams(run_id,title,visible_from,starts_at,ends_at,pass_percent)
      values ({},'Fictional exam',now()-interval '6 days',now()-interval '4 days',now()-interval '3 days',60);",
            q(&session),
            q(&course),
            q(&course),
            q(&learner),
            q(&admin),
            q(&course),
            q(&course),
        ))
        .await?;

        let preview = |who: &str, zone: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local timezone={};select public.course_closeout({})",
                q(zone),
                q(&course),
            );
            async move { db.actor_json(&who, &stmt).await }
        };
        let confirm = |token: &str, assignments: Value, who: &str, zone: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local timezone={};\n        select public.confirm_course_closeout({},{}, {}::jsonb)",
                q(zone),
                q(&course),
                q(token),
                q(&assignments.to_string()),
            );
            async move { db.actor_json(&who, &stmt).await }
        };

        assert_rejects_code(preview(&learner, "UTC").await, "42501");
        let original = preview(&admin, "UTC").await?;
        assert_eq!(original["can_close"], true);
        let original_kinds: Vec<&str> = original["items"]
            .as_array()
            .expect("original items")
            .iter()
            .map(|item| item["kind"].as_str().expect("item kind"))
            .collect();
        assert_eq!(original_kinds, vec!["attendance", "grade", "submission"]);
        assert_eq!(
            preview(&admin, "Australia/Brisbane").await?["review_token"],
            original["review_token"]
        );
        let original_token = original["review_token"]
            .as_str()
            .expect("original review_token");
        assert_rejects_code(
            confirm(original_token, json!({ "attendance": staff }), &admin, "UTC").await,
            "22023",
        );

        db.sql(&format!(
            "insert into private.course_attendance(session_id,user_id,state,register_status)\n      values({},{},'attended','present');",
            q(&session),
            q(&learner),
        ))
        .await?;
        assert_rejects_code(
            confirm(
                original_token,
                json!({ "attendance": staff, "grade": staff, "submission": staff }),
                &admin,
                "UTC",
            )
            .await,
            "40001",
        );

        let current = preview(&admin, "UTC").await?;
        let current_kinds: Vec<&str> = current["items"]
            .as_array()
            .expect("current items")
            .iter()
            .map(|item| item["kind"].as_str().expect("item kind"))
            .collect();
        assert_eq!(current_kinds, vec!["grade", "submission"]);
        let current_token = current["review_token"]
            .as_str()
            .expect("current review_token");
        assert_rejects_code(
            confirm(
                current_token,
                json!({ "grade": staff, "submission": staff }),
                &learner,
                "UTC",
            )
            .await,
            "42501",
        );

        let closed = confirm(
            current_token,
            json!({ "grade": staff, "submission": staff }),
            &admin,
            "Australia/Brisbane",
        )
        .await?;
        assert!(
            closed["confirmed_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "expected confirmed_at: {closed}"
        );
        let mut followup_keys: Vec<&str> = closed["followups"]
            .as_object()
            .expect("followups object")
            .keys()
            .map(String::as_str)
            .collect();
        followup_keys.sort_unstable();
        assert_eq!(followup_keys, vec!["grade", "submission"]);

        assert_eq!(
            confirm(
                current_token,
                json!({ "grade": staff, "submission": staff }),
                &admin,
                "UTC",
            )
            .await?["followups"],
            closed["followups"]
        );
        assert_rejects_code(
            confirm(
                current_token,
                json!({ "grade": admin, "submission": staff }),
                &admin,
                "UTC",
            )
            .await,
            "40001",
        );
        assert_rejects_code(
            confirm(
                current_token,
                json!({ "grade": staff, "submission": staff }),
                &staff,
                "UTC",
            )
            .await,
            "40001",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.work_tasks where assignee_id={}",
                q(&staff),
            ))
            .await?,
            "2"
        );

        let follow_up = closed["followups"]["grade"]["task_id"]
            .as_str()
            .expect("followUp task_id");
        let task = db
            .actor_json(
                &staff,
                &format!("select public.course_closeout_followup({})", q(follow_up)),
            )
            .await?;
        assert_eq!(task["course_run_id"], course);
        assert_eq!(task["state"], "open");
        let task_version = task["version"].as_i64().expect("task version");

        let change = |who: &str, state: &str, version: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "select public.set_course_closeout_followup_state({},{},{version})",
                q(follow_up),
                q(state),
            );
            async move { db.actor(&who, &stmt).await }
        };
        assert_rejects_code(change(&learner, "done", task_version).await, "42501");
        let done: Value = serde_json::from_str(&change(&staff, "done", task_version).await?)?;
        assert_eq!(done["state"], "done");
        assert_eq!(
            serde_json::from_str::<Value>(&change(&staff, "done", task_version).await?)?,
            done
        );
        assert_rejects_code(change(&staff, "doing", task_version).await, "40001");
        assert_eq!(
            preview(&admin, "UTC").await?["followups"]["grade"]["state"],
            "done"
        );

        let creation = db
            .sql_json(&format!(
                "select request_payload from private.work_tasks where id={}",
                q(follow_up),
            ))
            .await?;
        let mut save_payload = creation.as_object().expect("request_payload object").clone();
        save_payload.insert("assignee_id".to_owned(), json!(admin));
        save_payload.insert("state".to_owned(), json!("done"));
        let done_version = done["version"].as_i64().expect("done version");
        db.actor(
            &admin,
            &format!(
                "select public.save_work_task({},\n        {}::jsonb,{done_version})",
                q(follow_up),
                q(&Value::Object(save_payload).to_string()),
            ),
        )
        .await?;

        let old_token = "e".repeat(32);
        db.sql(&format!(
            "update private.course_closeout_reviews set review_token={}\n      where course_run_id={}",
            q(&old_token),
            q(&course),
        ))
        .await?;
        assert_eq!(preview(&admin, "UTC").await?["review_token"], old_token);
        let retried = confirm(
            &old_token,
            json!({ "grade": staff, "submission": staff }),
            &admin,
            "UTC",
        )
        .await?;
        assert_eq!(retried["confirmed_at"], closed["confirmed_at"]);
        assert_eq!(retried["followups"]["grade"]["task_id"], follow_up);
        assert_eq!(retried["followups"]["grade"]["state"], "done");
        assert_eq!(
            db.sql(&format!(
                "select assignee_id from private.work_tasks where id={}",
                q(follow_up),
            ))
            .await?,
            admin
        );
        assert_rejects_code(
            confirm(
                &old_token,
                json!({ "grade": admin, "submission": staff }),
                &admin,
                "UTC",
            )
            .await,
            "40001",
        );

        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium({},false,1,{})",
                q(&organisation),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_rejects_code(preview(&admin, "UTC").await, "42501");
        println!(
            "PASS Closeout detects real missing evidence, requires named work, and remains atomic and retry-safe"
        );
        Ok(())
    })
    .await
    .expect("db_course_closeout failed");
}
