//! Ported from `scripts/training-control-db-tests.mjs`.
//! Verifies real database calculations, permission boundaries and acknowledgement isolation.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

const REPORT_SQL: &str = "select public.training_control_center(current_date-2,current_date+5)";

async fn actor_aal2_json(db: &TestDatabase, user_id: &str, sql: &str) -> Result<Value, QaError> {
    let raw = db.actor_with_aal(user_id, "aal2", sql).await?;
    Ok(serde_json::from_str(&raw)?)
}

fn assert_err_matches_ci<T: std::fmt::Debug>(res: Result<T, QaError>, patterns: &[&str]) {
    let err = res.expect_err(&format!("expected error matching {patterns:?}"));
    let lower = err.message.to_ascii_lowercase();
    assert!(
        patterns
            .iter()
            .any(|p| lower.contains(&p.to_ascii_lowercase())),
        "expected one of {patterns:?}, got {err}"
    );
}

fn find_issue<'a>(report: &'a Value, code: &str) -> Result<&'a Value, QaError> {
    report["operations"]["issues"]
        .as_array()
        .ok_or_else(|| QaError::new("expected operations.issues array"))?
        .iter()
        .find(|item| item["code"] == code)
        .ok_or_else(|| QaError::new(format!("missing issue '{code}'")))
}

#[tokio::test]
async fn db_training_control() {
    if !qa::require_portal_test_mode("db_training_control") {
        return;
    }

    with_default_test_database("training_control", |db| async move {
        let admin = random_uuid();
        let second = random_uuid();
        let lecturer = random_uuid();
        let template = random_uuid();
        let course = random_uuid();
        let organisation = random_uuid();
        let topic = random_uuid();

        db.sql(&format!(
            "
    insert into auth.users(id,email) values
      ({},'training-control-admin@example.invalid'),
      ({},'training-control-second@example.invalid'),
      ({},'training-control-lecturer@example.invalid');
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'admin'),({},'lecturer');
    insert into public.course_templates(id,title) values
      ({},'Fictional metrics class');
    insert into public.organisations(id,name) values
      ({},'Fictional training company');
    insert into public.topics(id,kind,label_de,label_en) values
      ({},'topic','Fiktives Thema','Fictional topic');
    insert into public.course_template_topics(template_id,topic_id) values
      ({},{});
    insert into public.course_runs(id,template_id,organisation_id,published) values
      ({},{},{},true);
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values ({},(current_date + 1)::timestamptz + interval '9 hours',(current_date + 1)::timestamptz + interval '10 hours 30 minutes');
    insert into public.lecturer_availability(id,user_id,kind,starts_at,ends_at,share_with_management,notes)
    values (gen_random_uuid(),{},'available',(current_date + 1)::timestamptz + interval '9 hours',(current_date + 1)::timestamptz + interval '13 hours',true,'private availability note'),
      (gen_random_uuid(),{},'unavailable',(current_date + 1)::timestamptz + interval '10 hours',(current_date + 1)::timestamptz + interval '11 hours',true,'private absence note');
  ",
            q(&admin),
            q(&second),
            q(&lecturer),
            q(&admin),
            q(&second),
            q(&lecturer),
            q(&template),
            q(&organisation),
            q(&topic),
            q(&template),
            q(&topic),
            q(&course),
            q(&template),
            q(&organisation),
            q(&course),
            q(&lecturer),
            q(&lecturer),
        ))
        .await?;

        let fetch = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            async move { actor_aal2_json(&db, &who, REPORT_SQL).await }
        };

        let initial = fetch(&admin).await?;
        assert_eq!(initial["operations"]["upcoming"], json!(1));
        assert_eq!(initial["operations"]["unstaffed"], json!(1));
        assert_eq!(initial["operations"]["assigned_minutes"].as_f64(), Some(0.0));
        assert_eq!(initial["operations"]["unassigned_minutes"].as_f64(), Some(90.0));
        assert_eq!(initial["operations"]["attention"], json!(1));
        assert_eq!(
            initial["filters"],
            json!({
                "organisations": [
                    { "id": organisation, "name": "Fictional training company" },
                ],
                "topics": [
                    {
                        "id": topic,
                        "label_de": "Fiktives Thema",
                        "label_en": "Fictional topic",
                    },
                ],
            })
        );

        let filtered = |org: String, top: String| {
            let db = db.clone();
            let admin = admin.clone();
            async move {
                actor_aal2_json(
                    &db,
                    &admin,
                    &format!(
                        "select public.training_control_center(current_date-2,current_date+5,{},{})",
                        q(&org),
                        q(&top),
                    ),
                )
                .await
            }
        };
        assert_eq!(
            filtered(organisation.clone(), topic.clone()).await?["operations"]["upcoming"],
            json!(1)
        );
        assert_eq!(
            filtered(random_uuid(), topic.clone()).await?["operations"]["upcoming"],
            json!(0)
        );
        let missing = filtered(organisation.clone(), random_uuid()).await?;
        assert_eq!(missing["operations"]["upcoming"], json!(0));
        assert_eq!(missing["capacity"], initial["capacity"]);

        let staffing = find_issue(&initial, "staffing")?;
        assert!(!staffing["acknowledged"].as_bool().unwrap_or(false));
        let staffing_fingerprint = staffing["fingerprint"]
            .as_str()
            .ok_or_else(|| QaError::new("missing staffing.fingerprint"))?
            .to_owned();

        let issues = initial["operations"]["issues"]
            .as_array()
            .ok_or_else(|| QaError::new("expected operations.issues array"))?;
        assert_eq!(issues.iter().filter(|item| item["code"] == "delivery").count(), 1);
        // Management and company preparation starts before a lecturer is assigned,
        // including an explicit exam decision owned by management in the meantime.
        assert_eq!(
            issues
                .iter()
                .filter(|item| item["code"] == "preparation")
                .count(),
            1
        );

        let readiness_list = actor_aal2_json(
            &db,
            &admin,
            &format!("select public.course_readiness({})", q(&course)),
        )
        .await?;
        let unassigned_readiness = readiness_list
            .as_array()
            .and_then(|arr| arr.first())
            .ok_or_else(|| QaError::new("expected course_readiness array element"))?;
        let checks = unassigned_readiness["checks"]
            .as_array()
            .ok_or_else(|| QaError::new("expected checks array"))?;
        let mut non_lecturer_incomplete: Vec<&str> = checks
            .iter()
            .filter(|c| {
                c["applicable"] == true && c["complete"] == false && c["responsible"] != "lecturer"
            })
            .filter_map(|c| c["code"].as_str())
            .collect();
        non_lecturer_incomplete.sort_unstable();
        assert_eq!(
            non_lecturer_incomplete,
            ["contact", "delivery", "exam", "sessions"]
        );
        let exam_check = checks
            .iter()
            .find(|c| c["code"] == "exam")
            .ok_or_else(|| QaError::new("missing exam check"))?;
        assert_eq!(exam_check["responsible"], json!("management"));
        assert_eq!(unassigned_readiness["exam_decision"]["state"], json!("undecided"));
        assert!(
            !checks
                .iter()
                .any(|c| c["applicable"] == true && c["responsible"] == "lecturer")
        );
        assert!(
            !issues
                .iter()
                .any(|item| item.as_object().is_some_and(|obj| obj.contains_key("meeting_url")))
        );
        assert_eq!(
            initial["receivables"],
            json!({ "currencies": [], "overdue": [] })
        );
        let free_minutes_sum: i64 = initial["capacity"]["weeks"]
            .as_array()
            .ok_or_else(|| QaError::new("expected capacity.weeks array"))?
            .iter()
            .filter_map(|week| {
                week["free_minutes"].as_i64().or_else(|| {
                    week["free_minutes"]
                        .as_f64()
                        .filter(|v| v.is_finite() && v.fract() == 0.0)
                        .map(|v| v as i64)
                })
            })
            .sum();
        assert_eq!(free_minutes_sum, 180);
        assert_eq!(
            initial["capacity"]["absences"]
                .as_array()
                .ok_or_else(|| QaError::new("expected capacity.absences array"))?
                .len(),
            1
        );
        assert!(!serde_json::to_string(&initial["capacity"])?.contains("private"));

        let assignees = actor_aal2_json(
            &db,
            &admin,
            "select public.training_escalation_assignees()",
        )
        .await?;
        assert!(
            assignees
                .as_array()
                .ok_or_else(|| QaError::new("expected assignees array"))?
                .iter()
                .any(|item| item["id"] == second)
        );
        assert_err_matches_ci(
            actor_aal2_json(
                &db,
                &lecturer,
                "select public.training_escalation_assignees()",
            )
            .await,
            &["permission", "privilege"],
        );

        let escalate = |who: &str, fingerprint: String, assignee: String| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.clone();
            async move {
                actor_aal2_json(
                    &db,
                    &who,
                    &format!(
                        "select public.escalate_training_issue(
      {},'staffing',{},current_date-2,current_date+5,
      {},now()+interval '2 hours','Arrange a qualified substitute')",
                        q(&course),
                        q(&fingerprint),
                        q(&assignee),
                    ),
                )
                .await
            }
        };
        assert_err_matches_ci(
            escalate(&lecturer, staffing_fingerprint.clone(), second.clone()).await,
            &["permission", "privilege"],
        );
        assert_err_matches_ci(
            escalate(&admin, "a".repeat(32), second.clone()).await,
            &["issue has changed"],
        );
        assert_err_matches_ci(
            escalate(&admin, staffing_fingerprint.clone(), random_uuid()).await,
            &["Staff assignee"],
        );

        let (task_res, replay_res) = tokio::join!(
            escalate(&admin, staffing_fingerprint.clone(), second.clone()),
            escalate(&second, staffing_fingerprint.clone(), second.clone()),
        );
        let task = task_res?;
        let replay = replay_res?;
        assert_eq!(task, replay);
        assert_eq!(task["state"], json!("open"));
        let second_report = fetch(&second).await?;
        assert_eq!(find_issue(&second_report, "staffing")?["escalation"], task);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.training_control_escalations where run_id={}",
                q(&course),
            ))
            .await?,
            "1"
        );

        let task_id = task["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing task.id"))?
            .to_owned();
        let read_task = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let task_id = task_id.clone();
            async move {
                actor_aal2_json(
                    &db,
                    &who,
                    &format!("select public.training_escalation_detail({})", q(&task_id)),
                )
                .await
            }
        };
        let second_task = read_task(&second).await?;
        let description = second_task["description"]
            .as_str()
            .ok_or_else(|| QaError::new("missing task description"))?;
        assert!(
            description.contains("qualified substitute"),
            "unexpected description: {description}"
        );
        assert_err_matches_ci(read_task(&lecturer).await, &["permission", "privilege"]);

        let finish = || {
            let db = db.clone();
            let second = second.clone();
            let task_id = task_id.clone();
            async move {
                actor_aal2_json(
                    &db,
                    &second,
                    &format!(
                        "select public.set_training_escalation_state({},'done',1)",
                        q(&task_id),
                    ),
                )
                .await
            }
        };
        let finished = finish().await?;
        assert_eq!(finished["state"], json!("done"));
        assert_eq!(finish().await?, finished);
        let second_after_done = fetch(&second).await?;
        assert_eq!(
            find_issue(&second_after_done, "staffing")?["escalation"]["state"],
            json!("done")
        );

        let write = |value: bool| {
            let db = db.clone();
            let admin = admin.clone();
            let course = course.clone();
            let fp = staffing_fingerprint.clone();
            async move {
                db.actor_with_aal(
                    &admin,
                    "aal2",
                    &format!(
                        "select public.acknowledge_training_issue({},'staffing',{},{value})",
                        q(&course),
                        q(&fp),
                    ),
                )
                .await
            }
        };
        write(true).await?;
        write(true).await?;
        let admin_acked = fetch(&admin).await?;
        assert_eq!(
            find_issue(&admin_acked, "staffing")?["acknowledged"],
            json!(true)
        );
        let second_unacked = fetch(&second).await?;
        assert_eq!(
            find_issue(&second_unacked, "staffing")?["acknowledged"],
            json!(false)
        );
        write(false).await?;
        let admin_unacked = fetch(&admin).await?;
        assert_eq!(
            find_issue(&admin_unacked, "staffing")?["acknowledged"],
            json!(false)
        );

        assert_err_matches_ci(
            db.actor_with_aal(&lecturer, "aal2", REPORT_SQL).await,
            &["permission", "privilege"],
        );
        let span_err = db
            .actor_with_aal(
                &admin,
                "aal2",
                "select public.training_control_center(current_date,current_date+120)",
            )
            .await
            .expect_err("expected 93 days error");
        assert!(span_err.matches("93 days"), "{span_err}");

        println!(
            "PASS training period, coverage, deduplicated exceptions, scoped acknowledgements and authorisation"
        );
        Ok(())
    })
    .await
    .expect("db_training_control failed");
}
