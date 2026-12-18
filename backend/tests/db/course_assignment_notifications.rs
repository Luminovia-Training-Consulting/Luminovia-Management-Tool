//! Ported from `scripts/course-assignment-notifications-db-tests.mjs`.
//! Exercise first-publication assignment notices with current learner permissions.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

const NOTICE_KIND: &str = "course_assignment_published";

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

async fn rpc(db: &TestDatabase, id: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.actor_json(
        id,
        &format!("select to_jsonb(public.{name}({}))", args.join(",")),
    )
    .await
}

async fn action(
    db: &TestDatabase,
    author: &str,
    run: &str,
    assignment_id: &str,
    command: &str,
    input: &Value,
    version: i64,
) -> Result<Value, QaError> {
    rpc(
        db,
        author,
        "course_assignment_action",
        &[
            q(run),
            q(assignment_id),
            q(command),
            q(&input.to_string()),
            version.to_string(),
        ],
    )
    .await
}

async fn inbox(db: &TestDatabase, id: &str) -> Result<Vec<Value>, QaError> {
    let res = rpc(db, id, "notification_inbox", &[]).await?;
    let items = res["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox missing items array"))?;
    Ok(items
        .iter()
        .filter(|item| item["kind"].as_str() == Some(NOTICE_KIND))
        .cloned()
        .collect())
}

async fn stored(db: &TestDatabase, assignment_id: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .sql_json(&format!(
            "select coalesce(jsonb_agg(jsonb_build_object('id',id,'user_id',user_id,'read_at',read_at,'created_at',created_at) \
             order by user_id),'[]'::jsonb) from public.notifications \
             where kind = {} and resource_id = {};",
            q(NOTICE_KIND),
            q(assignment_id),
        ))
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("stored notifications did not return JSON array"))
}

#[tokio::test]
async fn db_course_assignment_notifications() {
    if !qa::require_portal_test_mode("db_course_assignment_notifications") {
        return;
    }

    with_default_test_database("course_assignment_notices", |db| async move {
        let admin = random_uuid();
        let learner = random_uuid();
        let classmate = random_uuid();
        let opted_out = random_uuid();
        let removed = random_uuid();
        let other_course = random_uuid();
        let company = random_uuid();
        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let unrelated_run = random_uuid();
        let assignment = random_uuid();

        let participants = [&learner, &classmate, &opted_out, &removed, &other_course];
        let people = [
            &admin,
            &company,
            &learner,
            &classmate,
            &opted_out,
            &removed,
            &other_course,
        ];
        let users_values = people
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let participant_roles = participants
            .iter()
            .map(|id| format!("({},'participant')", q(id)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
              {users_values};
             insert into public.user_roles(user_id,role) values
              ({admin},'admin'),({company},'client'),
              {participant_roles};
             insert into public.organisations(id,name) values ({org},'Fictional publication company');
             insert into public.client_organisation_memberships(user_id,organisation_id)
              values ({company},{org});
             insert into public.course_templates(id,title,syllabus)
              values ({template},'Fictional course','Fictional syllabus');
             insert into public.course_runs(id,template_id,organisation_id)
              values ({run},{template},{org}),({unrelated_run},{template},{org});
             insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by) values
              ({run},{learner},'enrolled',{admin}),
              ({run},{classmate},'enrolled',{admin}),
              ({run},{opted_out},'enrolled',{admin}),
              ({run},{removed},'removed',{admin}),
              ({unrelated_run},{other_course},'enrolled',{admin});
             update private.notification_preferences set job_updates = false where user_id = {opted_out};
             update private.delivery_preferences set email_enabled = true where user_id = {learner};
             update private.push_configuration set enabled = true;
             insert into private.push_subscriptions(user_id,endpoint,p256dh,auth_secret,device_token,label)
              values ({learner},'https://fcm.googleapis.com/assignment-notice/fixture','fixture','fixture',gen_random_uuid(),'Fictional device');",
            admin = q(&admin),
            company = q(&company),
            org = q(&org),
            template = q(&template),
            run = q(&run),
            unrelated_run = q(&unrelated_run),
            learner = q(&learner),
            classmate = q(&classmate),
            opted_out = q(&opted_out),
            removed = q(&removed),
            other_course = q(&other_course),
        ))
        .await?;

        for participant in participants {
            let link = random_uuid();
            db.sql(&format!(
                "insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
                  select {},{},{},{},luminovia_user_id,id,'accepted',now() + interval '2 days'
                  from public.profiles where id={};
                 insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
                  values ({},{},'active',{},{},now());",
                q(&link),
                q(&org),
                q(&admin),
                q(&random_uuid()),
                q(participant),
                q(&org),
                q(participant),
                q(&link),
                q(&admin),
            ))
            .await?;
        }

        let due_at = format_utc_millis(now_ms() + 60 * 60 * 1000)?;
        let definition = json!({
            "title": "Fictional practical assignment",
            "instructions": "Instructions belong to the course workspace.",
            "due_at": due_at,
            "max_attempts": 1,
            "rubric": [
                {
                    "label": "Evidence quality",
                    "levels": [
                        { "label": "Missing", "points": 0 },
                        { "label": "Complete", "points": 8 },
                    ],
                },
            ],
        });

        rpc(
            &db,
            &admin,
            "set_company_premium",
            &[
                q(&org),
                "true".to_owned(),
                "0".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;

        action(&db, &admin, &run, &assignment, "save", &definition, 0).await?;
        assert_rejects(
            action(&db, &learner, &run, &assignment, "publish", &json!({}), 1).await,
            "42501",
        );
        assert_rejects(
            action(&db, &admin, &run, &assignment, "publish", &json!({}), 0).await,
            "PT409",
        );
        assert_eq!(stored(&db, &assignment).await?, Vec::<Value>::new());
        println!("PASS drafts, an unauthorized publish and a stale publish have no inbox side effects");

        action(&db, &admin, &run, &assignment, "publish", &json!({}), 1).await?;
        let notices = stored(&db, &assignment).await?;
        let notice_users: Vec<String> = notices
            .iter()
            .filter_map(|n| n["user_id"].as_str().map(str::to_owned))
            .collect();
        let mut expected_recipients = vec![learner.clone(), classmate.clone()];
        expected_recipients.sort();
        assert_eq!(notice_users, expected_recipients);

        let expected_href = format!("/courses/{run}/workspace?assignment={assignment}#course-submissions");
        for recipient in [&learner, &classmate] {
            let items = inbox(&db, recipient).await?;
            assert_eq!(items.len(), 1);
            let item = &items[0];
            assert_eq!(item["title"], definition["title"]);
            assert_eq!(item["href"], expected_href);
            assert_eq!(item["read_at"], Value::Null);
            let serialized = item.to_string();
            assert!(!serialized.contains("Instructions belong to the course workspace."));
            assert!(!serialized.contains("Evidence quality"));
        }
        for excluded in [&admin, &company, &opted_out, &removed, &other_course] {
            assert_eq!(inbox(&db, excluded).await?, Vec::<Value>::new());
        }
        assert_eq!(
            db.sql(&format!(
                "select (
                  select count(*) from private.notification_email_outbox queue join public.notifications notice on notice.id = queue.notification_id
                  where notice.kind = {kind}) + (
                  select count(*) from private.notification_push_outbox queue join public.notifications notice on notice.id = queue.notification_id
                  where notice.kind = {kind});",
                kind = q(NOTICE_KIND),
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.notification_delivery_allowed({},{},{});",
                q(&learner),
                q(NOTICE_KIND),
                q(&assignment),
            ))
            .await?,
            "f"
        );
        println!(
            "PASS publication notifies only opted-in current learners with a scoped in-app title and no external delivery"
        );

        let learner_notice_id = inbox(&db, &learner).await?[0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("learner notice missing id"))?
            .to_owned();
        rpc(
            &db,
            &learner,
            "mark_notifications",
            &[
                format!("array[{}]::uuid[]", q(&learner_notice_id)),
                "null".to_owned(),
                "true".to_owned(),
            ],
        )
        .await?;
        let stored_read_state = stored(&db, &assignment).await?;
        let learner_stored = stored_read_state
            .iter()
            .find(|item| item["user_id"].as_str() == Some(learner.as_str()))
            .ok_or_else(|| QaError::new("missing stored notice for learner"))?;
        assert!(
            learner_stored["read_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );

        action(&db, &admin, &run, &assignment, "publish", &json!({}), 1).await?;
        let mut revised = definition.clone();
        revised["title"] = json!("Fictional revised assignment");
        action(&db, &admin, &run, &assignment, "save", &revised, 1).await?;
        assert_eq!(inbox(&db, &learner).await?[0]["title"], definition["title"]);
        action(&db, &admin, &run, &assignment, "publish", &json!({}), 2).await?;
        assert_eq!(stored(&db, &assignment).await?, stored_read_state);
        assert_eq!(
            inbox(&db, &learner).await?[0]["title"],
            "Fictional revised assignment"
        );
        println!(
            "PASS retries and publishing a new revision preserve the original notice, read state and published-title boundary"
        );

        let second_assignment = random_uuid();
        db.sql(&format!(
            "update private.notification_preferences set job_updates = false where user_id = {};
             update private.notification_preferences set job_updates = true where user_id = {};",
            q(&learner),
            q(&opted_out),
        ))
        .await?;
        action(&db, &admin, &run, &second_assignment, "save", &definition, 0).await?;
        action(
            &db,
            &admin,
            &run,
            &second_assignment,
            "publish",
            &json!({}),
            1,
        )
        .await?;
        let second_notice_users: Vec<String> = stored(&db, &second_assignment)
            .await?
            .iter()
            .filter_map(|item| item["user_id"].as_str().map(str::to_owned))
            .collect();
        let mut expected_second = vec![classmate.clone(), opted_out.clone()];
        expected_second.sort();
        assert_eq!(second_notice_users, expected_second);
        assert_eq!(inbox(&db, &learner).await?.len(), 1);
        assert_eq!(inbox(&db, &opted_out).await?.len(), 1);

        db.sql(&format!(
            "update public.course_enrolments set status = 'removed'
             where course_run_id = {} and user_id = {};",
            q(&run),
            q(&learner),
        ))
        .await?;
        assert_eq!(inbox(&db, &learner).await?, Vec::<Value>::new());
        assert_eq!(stored(&db, &assignment).await?, stored_read_state);
        assert_eq!(inbox(&db, &classmate).await?.len(), 2);
        println!(
            "PASS future publications follow current preferences and revocation immediately hides the retained original notice"
        );
        Ok(())
    })
    .await
    .expect("db_course_assignment_notifications failed");
}
