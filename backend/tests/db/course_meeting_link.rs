//! Ported from `scripts/course-meeting-link-db-tests.mjs`.
//! Exercises current course scopes, publication and audit against an owned PostgreSQL replay.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_icase<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching /{pattern}/i"));
    assert!(
        err.message
            .to_ascii_lowercase()
            .contains(&pattern.to_ascii_lowercase()),
        "expected /{pattern}/i, got {err}"
    );
}

fn session_ids(ws: &Value) -> Vec<&str> {
    ws["sessions"]
        .as_array()
        .expect("expected sessions array")
        .iter()
        .map(|s| s["id"].as_str().expect("expected session id"))
        .collect()
}

async fn workspace(db: &TestDatabase, who: &str, course: &str) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!("select public.course_workspace({})", q(course)),
    )
    .await
}

async fn save_meeting_link(
    db: &TestDatabase,
    who: &str,
    url: Option<&str>,
    version: i64,
    course: &str,
) -> Result<Value, QaError> {
    let url_sql = match url {
        Some(u) => q(u),
        None => "null".to_owned(),
    };
    db.actor_json(
        who,
        &format!(
            "select public.set_course_meeting_link({},{url_sql},{version})",
            q(course),
        ),
    )
    .await
}

#[tokio::test]
async fn db_course_meeting_link() {
    if !qa::require_portal_test_mode("db_course_meeting_link") {
        return;
    }

    with_default_test_database("course_meeting_link", |db| async move {
        let manager = random_uuid();
        let teacher = random_uuid();
        let learner = random_uuid();
        let client = random_uuid();
        let unrelated = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let onsite = random_uuid();
        let foreign = random_uuid();
        let session = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();

        let venue = "https://training.example.invalid/scheduled";
        let first_url = "https://training.example.invalid:444/Join%20Now?pwd=one#classroom";
        let second_url = "https://other.example.invalid/j/345?pwd=two";

        let user_rows = [&manager, &teacher, &learner, &client, &unrelated]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      {user_rows};
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'lecturer'),({},'participant'),
      ({},'client'),({},'lecturer');
    insert into public.organisations(id,name) values
      ({},'Fictional academy A'),({},'Fictional academy B');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values ({},{});
    insert into public.course_templates(id,title) values ({},'Fictional course');
    insert into public.course_runs(id,template_id,organisation_id,delivery_type,venue) values
      ({},{},{},'online',{}),
      ({},{},{},'onsite','Fictional location'),
      ({},{},{},'online','');
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
      values ({},{},now()+interval '1 day',now()+interval '2 days');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values ({},{},'Fictional teaching assignment','Fictional customer','online','filled',100,'EUR','fixed_total',100,'Fictional terms');
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
      values ({},{},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);
    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
      select {},{},starts_at,ends_at from public.course_sessions where id={};
  ",
            q(&manager),
            q(&teacher),
            q(&learner),
            q(&client),
            q(&unrelated),
            q(&company),
            q(&other_company),
            q(&client),
            q(&company),
            q(&template),
            q(&run),
            q(&template),
            q(&company),
            q(venue),
            q(&onsite),
            q(&template),
            q(&company),
            q(&foreign),
            q(&template),
            q(&other_company),
            q(&session),
            q(&run),
            q(&job),
            q(&run),
            q(&claim),
            q(&job),
            q(&teacher),
            q(&random_uuid()),
            q(&claim),
            q(&teacher),
            q(&session),
        ))
        .await?;

        let toggle = |enabled: bool, version: i64, organisation: &str| {
            let db = db.clone();
            let manager = manager.clone();
            let stmt = format!(
                "select public.set_company_premium({},{enabled},{version},{})",
                q(organisation),
                q(&random_uuid()),
            );
            async move { db.actor(&manager, &stmt).await }
        };

        assert_err_icase(
            save_meeting_link(&db, &teacher, Some(first_url), 0, &run).await,
            "premium",
        );
        toggle(true, 0, &company).await?;
        toggle(true, 0, &other_company).await?;

        let identity = db
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&learner)
            ))
            .await?;
        db.actor(
            &manager,
            &format!(
                "select public.request_company_participant_link({},{},{})",
                q(&company),
                q(&identity),
                q(&random_uuid()),
            ),
        )
        .await?;
        db.actor(
            &learner,
            &format!(
                "select public.accept_company_participant_invitation({},1,{})",
                q(&company),
                q(&random_uuid()),
            ),
        )
        .await?;
        db.actor(
            &manager,
            &format!(
                "select public.manage_course_enrolment({},{},'enrolled')",
                q(&run),
                q(&learner),
            ),
        )
        .await?;

        let original = workspace(&db, &teacher, &run).await?;
        assert_eq!(
            original["meeting_link"],
            json!({
                "url": Value::Null,
                "version": 0,
                "can_edit": true,
            })
        );
        assert_eq!(original["venue"], venue);

        assert_err_icase(
            save_meeting_link(&db, &unrelated, Some(first_url), 0, &run).await,
            "unavailable",
        );
        assert_err_icase(
            save_meeting_link(&db, &teacher, Some(first_url), 0, &foreign).await,
            "unavailable",
        );
        assert_err_icase(
            save_meeting_link(&db, &learner, Some(first_url), 0, &run).await,
            "editor required",
        );
        assert_eq!(
            workspace(&db, &client, &run).await?["meeting_link"]["can_edit"],
            true
        );
        assert_err_icase(
            save_meeting_link(&db, &client, Some(first_url), 0, &foreign).await,
            "unavailable",
        );
        assert_eq!(
            workspace(&db, &manager, &onsite).await?["meeting_link"],
            Value::Null
        );
        assert_err_icase(
            save_meeting_link(&db, &manager, Some(first_url), 0, &onsite).await,
            "unavailable",
        );
        assert_err_icase(workspace(&db, &learner, &foreign).await, "unavailable");
        println!("PASS scoped lecturer editing and current enrolled learner access");

        let too_long_url = format!("https://training.example.invalid/{}", "x".repeat(2048));
        let invalid_urls = [
            "https:training.example.invalid",
            "https://user@training.example.invalid",
            "https://secret:password@training.example.invalid",
            "https://training.example.invalid\\path",
            "https://training.example.invalid/with space",
            "https://training.example.invalid/\u{0009}path",
            "https://training.example.invalid:65536/",
            "https://training.example.invalid:0/",
            "https://training..invalid/",
            too_long_url.as_str(),
            "http://training.example.invalid",
            "javascript:alert(1)",
            "",
        ];
        for invalid in invalid_urls {
            assert_err_icase(
                save_meeting_link(&db, &teacher, Some(invalid), 0, &run).await,
                "Invalid HTTPS course meeting link",
            );
        }

        assert_eq!(
            save_meeting_link(&db, &client, Some(first_url), 0, &run).await?,
            json!({
                "url": first_url,
                "version": 1,
                "can_edit": true,
                "company_platform": false,
            })
        );
        assert_eq!(
            workspace(&db, &learner, &run).await?["meeting_link"],
            json!({
                "url": first_url,
                "version": 1,
                "can_edit": false,
            })
        );
        assert_eq!(
            workspace(&db, &client, &run).await?["meeting_link"]["url"],
            first_url
        );

        db.actor(
            &manager,
            "select public.save_assignment_customer_settings('management_only',168,0)",
        )
        .await?;
        assert_eq!(
            workspace(&db, &teacher, &run).await?["meeting_link"],
            Value::Null
        );
        assert_eq!(workspace(&db, &teacher, &run).await?["venue"], "");
        assert_eq!(
            workspace(&db, &learner, &run).await?["meeting_link"]["url"],
            first_url
        );
        assert_eq!(
            workspace(&db, &client, &run).await?["meeting_link"]["url"],
            first_url
        );
        assert_err_icase(
            save_meeting_link(&db, &teacher, Some(second_url), 1, &run).await,
            "unavailable",
        );

        db.actor(
            &manager,
            "select public.save_assignment_customer_settings('scheduled',168,1)",
        )
        .await?;
        assert_eq!(
            workspace(&db, &teacher, &run).await?["meeting_link"]["url"],
            first_url
        );
        let learner_ws = workspace(&db, &learner, &run).await?;
        assert_eq!(learner_ws["venue"], venue);
        assert_eq!(session_ids(&learner_ws), vec![session.as_str()]);
        assert!(
            !db.actor(&learner, "select public.my_course_workspaces()")
                .await?
                .contains(first_url)
        );
        assert_err_icase(
            save_meeting_link(&db, &manager, Some(second_url), 0, &run).await,
            "PT409: Course meeting link changed",
        );
        assert_eq!(
            save_meeting_link(&db, &manager, Some(first_url), 1, &run).await?["version"],
            1
        );
        assert_eq!(
            save_meeting_link(&db, &manager, Some(second_url), 1, &run).await?["version"],
            2
        );
        assert_eq!(
            workspace(&db, &learner, &run).await?["meeting_link"]["url"],
            second_url
        );
        println!(
            "PASS HTTPS validation, exact links, unchanged locations and sessions, and version conflicts"
        );

        toggle(false, 1, &company).await?;
        let learner_standard = workspace(&db, &learner, &run).await?;
        assert_eq!(learner_standard["access"]["learner"], true);
        for who in [&manager, &teacher, &client, &learner] {
            let standard = workspace(&db, who, &run).await?;
            assert_eq!(standard["lms_enabled"], false);
            assert_eq!(standard["meeting_link"], Value::Null);
            assert_eq!(standard["venue"], "");
            assert_eq!(session_ids(&standard), vec![session.as_str()]);
        }
        assert_err_icase(
            save_meeting_link(&db, &teacher, Some(first_url), 2, &run).await,
            "premium",
        );
        assert_err_icase(
            save_meeting_link(&db, &client, Some(first_url), 2, &run).await,
            "premium",
        );
        toggle(true, 2, &company).await?;
        assert_eq!(
            workspace(&db, &learner, &run).await?["meeting_link"]["url"],
            second_url
        );

        db.sql(&format!(
            "update public.job_claims set status='cancelled' where id={}",
            q(&claim)
        ))
        .await?;
        assert_err_icase(
            save_meeting_link(&db, &teacher, Some(first_url), 2, &run).await,
            "unavailable",
        );
        assert_err_icase(workspace(&db, &teacher, &run).await, "unavailable");

        db.sql(&format!(
            "update public.course_sessions set starts_at=now()-interval '2 days',
    ends_at=now()-interval '1 day' where id={}",
            q(&session)
        ))
        .await?;
        assert_eq!(
            workspace(&db, &learner, &run).await?["meeting_link"],
            Value::Null
        );
        assert_err_icase(
            save_meeting_link(&db, &manager, Some(first_url), 2, &run).await,
            "unavailable",
        );

        db.sql(&format!(
            "update public.course_sessions set starts_at=now()+interval '1 day',
    ends_at=now()+interval '2 days' where id={}",
            q(&session)
        ))
        .await?;
        assert_eq!(
            save_meeting_link(&db, &manager, None, 2, &run).await?,
            json!({
                "url": Value::Null,
                "version": 3,
                "can_edit": true,
                "company_platform": false,
            })
        );
        assert_eq!(
            workspace(&db, &learner, &run).await?["meeting_link"],
            json!({
                "url": Value::Null,
                "version": 3,
                "can_edit": false,
            })
        );
        assert_eq!(
            db.sql_json(&format!(
                "select jsonb_agg(details order by (details->>'version')::integer)
      from public.audit_events where action='course.meeting_link.updated' and resource_id={}",
                q(&run)
            ))
            .await?,
            json!([
                { "version": 1, "configured": true },
                { "version": 2, "configured": true },
                { "version": 3, "configured": false },
            ])
        );
        assert_err_icase(
            db.actor(&learner, "select * from private.course_meeting_links")
                .await,
            "permission denied",
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.set_course_meeting_link(uuid,text,integer)','execute')",
            )
            .await?,
            "f"
        );
        println!(
            "PASS live Premium and instructor revocations, ended courses, clear and URL-free audit"
        );
        Ok(())
    })
    .await
    .expect("db_course_meeting_link failed");
}
