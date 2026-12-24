//! Live query-plan audit behind `PORTAL_TEST_MODE=1`.
//! Verifies `(SELECT auth.uid())` InitPlan evaluation and index usage under the
//! `authenticated` role on hot course, calendar, and readiness predicates.

use serde_json::Value;

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};

fn has_init_plan(node: &Value) -> bool {
    if node.get("Parent Relationship").and_then(Value::as_str) == Some("InitPlan") {
        return true;
    }
    node.get("Plans")
        .and_then(Value::as_array)
        .is_some_and(|plans| plans.iter().any(has_init_plan))
}

fn has_index_scan(node: &Value) -> bool {
    let uses_index = matches!(
        node.get("Node Type").and_then(Value::as_str),
        Some("Index Scan" | "Index Only Scan" | "Bitmap Index Scan")
    ) && node
        .get("Index Name")
        .and_then(Value::as_str)
        .is_some_and(|name| !name.is_empty());
    if uses_index {
        return true;
    }
    node.get("Plans")
        .and_then(Value::as_array)
        .is_some_and(|plans| plans.iter().any(has_index_scan))
}

async fn explain_plan(
    db: &TestDatabase,
    who: &str,
    query: &str,
    disable_seqscan: bool,
) -> Result<Value, qa::QaError> {
    let prefix = if disable_seqscan {
        "set local enable_seqscan = off; "
    } else {
        ""
    };
    let payload = db
        .actor_json(who, &format!("{prefix}explain (format json) {query}"))
        .await?;
    payload
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|entry| entry.get("Plan"))
        .cloned()
        .ok_or_else(|| qa::QaError::new(format!("missing EXPLAIN Plan for query: {query}")))
}

#[tokio::test]
async fn db_query_plan_audit() {
    if !qa::require_portal_test_mode("db_query_plan_audit") {
        return;
    }

    with_default_test_database("query_plan_audit", |db| async move {
        let admin = qa::util::random_uuid();
        let lecturer = qa::util::random_uuid();
        let learner = qa::util::random_uuid();
        let company = qa::util::random_uuid();
        let template = qa::util::random_uuid();
        let course_run = qa::util::random_uuid();
        let job = qa::util::random_uuid();
        let claim = qa::util::random_uuid();
        let global_event = qa::util::random_uuid();

        let roles = [
            (admin.as_str(), "admin"),
            (lecturer.as_str(), "lecturer"),
            (learner.as_str(), "participant"),
        ];
        let users_sql = roles
            .iter()
            .map(|(id, _)| {
                let email = format!("{id}@example.invalid");
                format!("({},{},now())", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {users_sql};\n\
             insert into public.user_roles(user_id,role) values {roles_sql};\n\
             insert into public.organisations(id,name) values ({},'Fictional plan audit org');\n\
             insert into public.course_templates(id,title,description) values ({},'Fictional plan course','Plan audit template');\n\
             insert into public.course_runs(id,template_id,organisation_id,published) values ({},{},{},true);\n\
             insert into public.course_sessions(course_run_id,starts_at,ends_at) values ({},now()+interval '5 days',now()+interval '5 days 2 hours');\n\
             insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)\n\
               values ({},{},'Fictional audit role','Fictional plan audit org','online','filled',100,'EUR','fixed_total',100,'Fictional terms');\n\
             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)\n\
               values ({},{},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);\n\
             insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by) values ({},{},'enrolled',{});\n\
             insert into public.global_events(id,title,starts_at,ends_at,published) values ({},'Fictional global event',now()+interval '3 days',now()+interval '3 days 1 hour',true);\n\
             insert into public.personal_events(user_id,title,starts_at,ends_at) values ({},'Fictional personal event',now()+interval '2 days',now()+interval '2 days 1 hour');\n\
             analyze public.course_runs, public.course_sessions, public.global_events, public.personal_events, public.jobs, public.job_claims, public.course_enrolments, public.profiles;",
            q(&company),
            q(&template),
            q(&course_run),
            q(&template),
            q(&company),
            q(&course_run),
            q(&job),
            q(&course_run),
            q(&claim),
            q(&job),
            q(&lecturer),
            q(&qa::util::random_uuid()),
            q(&course_run),
            q(&learner),
            q(&admin),
            q(&global_event),
            q(&lecturer),
        ))
        .await?;

        let course_plan = explain_plan(
            &db,
            &admin,
            &format!(
                "select id from public.course_runs where organisation_id = {} and archived_at is null",
                q(&company)
            ),
            true,
        )
        .await?;
        assert!(
            has_index_scan(&course_plan),
            "expected index scan on course_runs live organisation query: {course_plan}"
        );

        let session_plan = explain_plan(
            &db,
            &admin,
            &format!(
                "select id from public.course_sessions where course_run_id = {} and starts_at >= now()",
                q(&course_run)
            ),
            true,
        )
        .await?;
        assert!(
            has_index_scan(&session_plan),
            "expected index scan on course_sessions window query: {session_plan}"
        );

        let global_plan = explain_plan(
            &db,
            &lecturer,
            "select id from public.global_events where published and archived_at is null and starts_at >= now()",
            true,
        )
        .await?;
        assert!(
            has_index_scan(&global_plan),
            "expected index scan on global_events range query: {global_plan}"
        );

        let personal_plan = explain_plan(
            &db,
            &lecturer,
            "select id from public.personal_events where user_id = (select auth.uid()) and ends_at > now() and starts_at < now() + interval '30 days'",
            true,
        )
        .await?;
        assert!(
            has_init_plan(&personal_plan),
            "expected InitPlan for personal_events (select auth.uid()): {personal_plan}"
        );
        assert!(
            has_index_scan(&personal_plan),
            "expected index scan on personal_events user window query: {personal_plan}"
        );

        let readiness_plan = explain_plan(
            &db,
            &lecturer,
            &format!(
                "select j.id from public.jobs j join public.job_claims c on c.job_id = j.id where j.course_run_id = {} and c.lecturer_id = (select auth.uid()) and c.status = 'confirmed'",
                q(&course_run)
            ),
            true,
        )
        .await?;
        assert!(
            has_init_plan(&readiness_plan),
            "expected InitPlan for readiness claim (select auth.uid()): {readiness_plan}"
        );
        assert!(
            has_index_scan(&readiness_plan),
            "expected index scan on readiness jobs/job_claims query: {readiness_plan}"
        );

        let enrolment_plan = explain_plan(
            &db,
            &learner,
            "select course_run_id from public.course_enrolments where user_id = (select auth.uid()) and status = 'enrolled'",
            true,
        )
        .await?;
        assert!(
            has_init_plan(&enrolment_plan),
            "expected InitPlan for course_enrolments (select auth.uid()): {enrolment_plan}"
        );
        assert!(
            has_index_scan(&enrolment_plan),
            "expected index scan on course_enrolments user/status query: {enrolment_plan}"
        );

        let profile_plan = explain_plan(
            &db,
            &lecturer,
            "select id from public.profiles where id = (select auth.uid())",
            true,
        )
        .await?;
        assert!(
            has_init_plan(&profile_plan),
            "expected InitPlan for profiles (select auth.uid()): {profile_plan}"
        );
        assert!(
            has_index_scan(&profile_plan),
            "expected index scan on profiles primary-key lookup: {profile_plan}"
        );

        let cards = db
            .actor_json(
                &admin,
                &format!(
                    "select public.course_card_readiness(array[{}]::uuid[])",
                    q(&course_run)
                ),
            )
            .await?;
        assert_eq!(cards.as_array().map(Vec::len), Some(1));
        Ok(())
    })
    .await
    .expect("db_query_plan_audit failed");
}
