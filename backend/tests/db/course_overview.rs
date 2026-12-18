//! Ported from `scripts/course-overview-db-tests.mjs`.
//! Exercises the own-course dashboard projection against two fictional companies.

use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

async fn list_workspaces(db: &TestDatabase, who: &str) -> Result<Value, QaError> {
    db.actor_json(who, "select public.my_course_workspaces()")
        .await
}

async fn switch_premium(
    db: &TestDatabase,
    admin: &str,
    company: &str,
    enabled: bool,
    version: i64,
) -> Result<String, QaError> {
    db.actor(
        admin,
        &format!(
            "select public.set_company_premium({},{enabled},{version},{})",
            q(company),
            q(&random_uuid()),
        ),
    )
    .await
}

fn parse_timestamp_ms(raw: &str) -> Result<i64, QaError> {
    let trimmed = raw.trim();
    let dt = OffsetDateTime::parse(trimmed, &Rfc3339)
        .or_else(|_| {
            let mut normalized = trimmed.replace(' ', "T");
            if let Some(utc) = normalized.strip_suffix("+00") {
                normalized = format!("{utc}Z");
            } else {
                let bytes = normalized.as_bytes();
                if bytes.len() >= 3
                    && matches!(bytes[bytes.len() - 3], b'+' | b'-')
                    && bytes[bytes.len() - 2..].iter().all(u8::is_ascii_digit)
                {
                    normalized.push_str(":00");
                }
            }
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .map_err(|err| QaError::new(format!("Invalid timestamp '{trimmed}': {err}")))?;
    Ok((dt.unix_timestamp_nanos() / 1_000_000) as i64)
}

fn row_ids(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .expect("workspaces array")
        .iter()
        .map(|row| row["id"].as_str().expect("row id"))
        .collect()
}

fn find_by_id<'a>(value: &'a Value, id: &str) -> &'a Value {
    value
        .as_array()
        .expect("workspaces array")
        .iter()
        .find(|row| row["id"] == id)
        .unwrap_or_else(|| panic!("missing workspace row {id}"))
}

#[tokio::test]
async fn db_course_overview() {
    if !qa::require_portal_test_mode("db_course_overview") {
        return;
    }

    with_default_test_database("course_overview", |db| async move {
        let admin = random_uuid();
        let learner = random_uuid();
        let a = random_uuid();
        let b = random_uuid();
        let template = random_uuid();
        let run_a = random_uuid();
        let run_b = random_uuid();

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      ({},'overview-admin@example.invalid',now()),
      ({},'overview-learner@example.invalid',now());
    insert into public.user_roles(user_id,role) values ({},'admin'),({},'participant');
    insert into public.organisations(id,name) values ({},'Fictional studio A'),({},'Fictional studio B');
    insert into public.course_templates(id,title) values ({},'Fictional timetable');
    insert into public.course_runs(id,template_id,organisation_id)
      values({},{},{}),({},{},{});
    insert into public.course_sessions(course_run_id,starts_at,ends_at) values
      ({},now()-interval '2 days',now()-interval '1 day'),
      ({},now()+interval '1 day',now()+interval '25 hours'),
      ({},now()-interval '3 days',now()-interval '2 days');
  ",
            q(&admin),
            q(&learner),
            q(&admin),
            q(&learner),
            q(&a),
            q(&b),
            q(&template),
            q(&run_a),
            q(&template),
            q(&a),
            q(&run_b),
            q(&template),
            q(&b),
            q(&run_a),
            q(&run_a),
            q(&run_b),
        ))
        .await?;

        let teacher = random_uuid();
        let job = random_uuid();
        db.sql(&format!(
            "
    insert into auth.users(id,email) values ({},'overview-teacher@example.invalid');
    update public.profiles set display_name='Fictional teacher' where id={};
    insert into public.user_roles(user_id,role) values ({},'lecturer');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,
      amount,currency,rate_unit,total_amount,terms)
      values ({},{},'Fictional course','Fictional studio A','online','filled',
      'https://example.invalid/course',100,'EUR','fixed_total',100,'Fictional terms');
    insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,
      rate_unit,total_amount,terms,terms_version)
      values ({},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);
  ",
            q(&teacher),
            q(&teacher),
            q(&teacher),
            q(&job),
            q(&run_a),
            q(&job),
            q(&teacher),
            q(&random_uuid()),
        ))
        .await?;

        for (org, run) in [(&a, &run_a), (&b, &run_b)] {
            switch_premium(&db, &admin, org, true, 0).await?;
            let identity = db
                .sql(&format!(
                    "select luminovia_user_id from public.profiles where id={}",
                    q(&learner),
                ))
                .await?;
            db.actor(
                &admin,
                &format!(
                    "select public.request_company_participant_link({},{},{})",
                    q(org),
                    q(&identity),
                    q(&random_uuid()),
                ),
            )
            .await?;
            db.actor(
                &learner,
                &format!(
                    "select public.accept_company_participant_invitation({},1,{})",
                    q(org),
                    q(&random_uuid()),
                ),
            )
            .await?;
            db.actor(
                &admin,
                &format!(
                    "select public.manage_course_enrolment({},{},'enrolled')",
                    q(run),
                    q(&learner),
                ),
            )
            .await?;
        }

        let rows = list_workspaces(&db, &learner).await?;
        assert_eq!(rows.as_array().expect("rows array").len(), 2);
        let upcoming = find_by_id(&rows, &run_a);
        let completed = find_by_id(&rows, &run_b);
        assert_eq!(upcoming["organisation_name"], "Fictional studio A");
        assert_eq!(completed["organisation_name"], "Fictional studio B");
        assert!(completed["next_start_at"].is_null());
        assert_eq!(upcoming["instructor_names"], serde_json::json!(["Fictional teacher"]));
        assert_eq!(completed["instructor_names"], serde_json::json!([]));
        assert_eq!(upcoming["elapsed_session_count"], 1);
        assert_eq!(upcoming["session_count"], 2);
        assert_eq!(
            completed["elapsed_session_count"],
            completed["session_count"]
        );

        assert_eq!(
            row_ids(&list_workspaces(&db, &teacher).await?),
            vec![run_a.as_str()]
        );

        let expected_next_start = db
            .sql(&format!(
                "select min(starts_at) from public.course_sessions where course_run_id={} and starts_at>now()",
                q(&run_a),
            ))
            .await?;
        assert_eq!(
            parse_timestamp_ms(upcoming["next_start_at"].as_str().expect("next_start_at"))?,
            parse_timestamp_ms(&expected_next_start)?
        );

        switch_premium(&db, &admin, &a, false, 1).await?;
        let after_downgrade = list_workspaces(&db, &learner).await?;
        assert_eq!(
            after_downgrade.as_array().expect("after_downgrade array").len(),
            2
        );
        assert_eq!(find_by_id(&after_downgrade, &run_a)["lms_enabled"], false);
        assert_eq!(find_by_id(&after_downgrade, &run_b)["lms_enabled"], true);

        let standard_course = db
            .actor_json(
                &learner,
                &format!("select public.course_workspace({})", q(&run_a)),
            )
            .await?;
        assert_eq!(standard_course["access"]["learner"], true);
        assert_eq!(standard_course["lms_enabled"], false);

        let gradebook_err = db
            .actor(
                &learner,
                &format!("select public.course_gradebook({})", q(&run_a)),
            )
            .await
            .expect_err("expected 42501 for course_gradebook");
        assert!(
            gradebook_err.matches("42501"),
            "expected 42501, got {gradebook_err}"
        );

        let membership_version: i64 = db
            .sql(&format!(
                "select version from private.company_participant_memberships
     where organisation_id={} and user_id={}",
                q(&a),
                q(&learner),
            ))
            .await?
            .trim()
            .parse()
            .map_err(|err| QaError::new(format!("Invalid membership version: {err}")))?;
        db.actor(
            &admin,
            &format!(
                "select public.remove_company_participant({},{},{membership_version},{})",
                q(&a),
                q(&learner),
                q(&random_uuid()),
            ),
        )
        .await?;

        assert_eq!(
            row_ids(&list_workspaces(&db, &learner).await?),
            vec![run_b.as_str()]
        );
        assert_eq!(
            find_by_id(&list_workspaces(&db, &admin).await?, &run_a)["lms_enabled"],
            false
        );

        // The list ranks by the first session. Pick the first 200 authorised runs
        // before compiling their schedules, even when a cutoff falls on equal dates.
        let unscheduled = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id)
    values ({},{},{})",
            q(&unscheduled),
            q(&template),
            q(&a),
        ))
        .await?;
        let admin_rows = list_workspaces(&db, &admin).await?;
        let last = admin_rows
            .as_array()
            .expect("admin rows")
            .last()
            .expect("last workspace");
        assert_eq!(last["id"], unscheduled);
        assert!(last["starts_at"].is_null());
        assert!(last["ends_at"].is_null());
        assert!(last["next_start_at"].is_null());
        assert_eq!(last["session_count"], 0);
        assert_eq!(last["elapsed_session_count"], 0);

        let mut newer: Vec<String> = (0..205).map(|_| random_uuid()).collect();
        newer.sort();
        let newer_sql = newer.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
        db.sql(&format!(
            "
    insert into public.course_runs(id,template_id,organisation_id)
    select id,{},{} from unnest(array[{newer_sql}]::uuid[]) fixture(id);
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
    select id, statement_timestamp()+interval '10 days', statement_timestamp()+interval '10 days 1 hour'
    from public.course_runs where id = any(array[{newer_sql}]::uuid[]);
    update public.course_runs set archived_at=now() where id={};
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
    values ({},now()+interval '30 days',now()+interval '30 days 1 hour');
  ",
            q(&template),
            q(&a),
            q(&newer[0]),
            q(&run_a),
        ))
        .await?;

        let newest = list_workspaces(&db, &admin).await?;
        let expected_newest: Vec<&str> = newer[1..201].iter().map(String::as_str).collect();
        assert_eq!(row_ids(&newest), expected_newest);
        assert_eq!(newest[0]["session_count"], 1);
        assert_eq!(newest[0]["elapsed_session_count"], 0);
        assert_eq!(
            row_ids(&list_workspaces(&db, &teacher).await?),
            vec![run_a.as_str()]
        );
        assert_eq!(
            row_ids(&list_workspaces(&db, &learner).await?),
            vec![run_b.as_str()]
        );
        println!(
            "PASS bounded course catalogue, schedule totals, retained Standard courses and current membership scope"
        );

        Ok(())
    })
    .await
    .expect("db_course_overview failed");
}
