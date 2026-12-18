//! Ported from `scripts/schedule-db-tests.mjs`.
//! Real disposable checks: a scheduling API must never create an infinite
//! booking. Migration rejection retains prior data instead of rewriting work.

use std::future::Future;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::read_migration_text;

const ADMIN: &str = "b5000000-0000-4000-8000-000000000001";
const TEACHER: &str = "b5000000-0000-4000-8000-000000000002";
const PEER: &str = "b5000000-0000-4000-8000-000000000003";
const REQUEST: &str = "b5000000-0000-4000-8000-000000000004";

const SCOPED_COUNTS: &str = "select jsonb_build_object('organisations',(select count(*) from public.organisations),'templates',(select count(*) from public.course_templates),'runs',(select count(*) from public.course_runs),'jobs',(select count(*) from public.jobs),'sessions',(select count(*) from public.course_sessions),'offers',(select count(*) from public.job_sessions),'audit',(select count(*) from public.audit_events))::text";

fn base_payload() -> Value {
    json!({
        "title": "Fictional finite scheduling audit",
        "customer_name": "Fictional temporal audit",
        "delivery_type": "online",
        "status": "published",
        "amount": 100,
        "total_amount": 100,
        "currency": "EUR",
        "rate_unit": "fixed_total",
        "terms": "Preserved fictional agreement",
        "sessions": [
            {"starts_at": "2037-06-01T08:00:00Z", "ends_at": "2037-06-01T09:00:00Z"},
            {"starts_at": "2037-06-01T09:00:00Z", "ends_at": "2037-06-01T10:00:00Z"},
        ],
    })
}

/// Compares JSON values with JavaScript numeric semantics (`100` == `100.0`).
fn json_eq_js(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            na == nb
                || match (na.as_f64(), nb.as_f64()) {
                    (Some(fa), Some(fb)) => fa == fb,
                    _ => false,
                }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq_js(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq_js(v, vb)))
        }
        _ => a == b,
    }
}

async fn seed(db: &TestDatabase) -> Result<(), QaError> {
    db.sql(&format!(
        "insert into auth.users(id, email)
         values ('{ADMIN}', 'time-admin@example.invalid'),
                ('{TEACHER}', 'time-teacher@example.invalid'),
                ('{PEER}', 'time-peer@example.invalid');
        insert into public.user_roles(user_id, role)
        values ('{ADMIN}', 'admin'),
               ('{TEACHER}', 'lecturer'),
               ('{PEER}', 'lecturer');"
    ))
    .await?;
    Ok(())
}

async fn run_check<F, Fut>(checks: &mut usize, name: &str, fn_body: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    fn_body().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

#[tokio::test]
async fn db_schedule_finite() {
    if !qa::require_portal_test_mode("db_schedule_finite") {
        return;
    }

    with_default_test_database("schedule_finite", |db| async move {
        db.apply_password_only_permission_policy().await?;
        seed(&db).await?;
        takeover_lecturer_fixtures(&db, &[TEACHER], true).await?;

        let payload = base_payload();
        let mut checks: usize = 0;

        let create = |values: Value| {
            let db = db.clone();
            async move {
                db.actor_with_aal(
                    ADMIN,
                    "aal1",
                    &format!("select public.create_job({}::jsonb)", q(&values.to_string())),
                )
                .await
            }
        };

        run_check(
            &mut checks,
            "Legacy job API rejects an infinite final session and rolls back its whole organisation/course/job graph",
            || async {
                let before = db.sql(SCOPED_COUNTS).await?;
                let mut bad = payload.clone();
                bad["sessions"] =
                    json!([{"starts_at": "2037-06-01T08:00:00Z", "ends_at": "infinity"}]);
                let err = create(bad).await.expect_err("expected finite_interval");
                assert!(err.matches("finite_interval"), "{err}");
                assert_eq!(db.sql(SCOPED_COUNTS).await?, before);
                assert_eq!(db.sql("select count(*) from public.job_claims").await?, "0");
                assert_eq!(
                    db.sql("select count(*) from public.assignment_sessions")
                        .await?,
                    "0"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Own private-event inserts and updates reject nonfinite bounds without changing the saved interval",
            || async {
                let err = db
                    .actor(
                        PEER,
                        &format!(
                            "insert into public.personal_events(user_id,title,starts_at,ends_at) values('{PEER}','Fictional infinite private block','2037-01-01','infinity')"
                        ),
                    )
                    .await
                    .expect_err("expected finite_interval");
                assert!(err.matches("finite_interval"), "{err}");

                let event = db
                    .actor(
                        PEER,
                        &format!(
                            "insert into public.personal_events(user_id,title,starts_at,ends_at) values('{PEER}','Fictional private interval','2037-01-01T08:00Z','2037-01-01T09:00Z') returning id"
                        ),
                    )
                    .await?;
                let before = db
                    .sql(&format!(
                        "select to_jsonb(e)::text from public.personal_events e where id='{event}'"
                    ))
                    .await?;
                for (column, value) in [("starts_at", "-infinity"), ("ends_at", "infinity")] {
                    let err = db
                        .actor(
                            PEER,
                            &format!(
                                "update public.personal_events set {column}='{value}' where id='{event}'"
                            ),
                        )
                        .await
                        .expect_err("expected finite_interval");
                    assert!(err.matches("finite_interval"), "{err}");
                }
                assert_eq!(
                    db.sql(&format!(
                        "select to_jsonb(e)::text from public.personal_events e where id='{event}'"
                    ))
                    .await?,
                    before
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Job deadlines reject both infinities while finite and explicitly absent deadlines remain usable",
            || async {
                for claim_deadline in ["infinity", "-infinity"] {
                    let mut bad = payload.clone();
                    bad["claim_deadline"] = json!(claim_deadline);
                    let err = create(bad)
                        .await
                        .expect_err("expected finite_claim_deadline");
                    assert!(err.matches("finite_claim_deadline"), "{err}");
                }
                assert_eq!(db.sql("select count(*) from public.jobs").await?, "0");

                let mut finite_deadline = payload.clone();
                finite_deadline["claim_deadline"] = json!("2037-05-01T08:00:00Z");
                assert!(!create(finite_deadline).await?.is_empty());

                let mut null_deadline = payload.clone();
                null_deadline["claim_deadline"] = Value::Null;
                assert!(!create(null_deadline).await?.is_empty());
                Ok(())
            },
        )
        .await?;

        let mut job = String::new();
        let mut claim = String::new();

        run_check(
            &mut checks,
            "Adjacent finite sessions still claim atomically and preserve accepted amount, terms and exact instants",
            || async {
                job = create(payload.clone()).await?;
                let result: Value = serde_json::from_str(
                    &db.actor(
                        TEACHER,
                        &format!("select public.claim_job('{job}','{REQUEST}',1)"),
                    )
                    .await?,
                )?;
                assert_eq!(result["status"], "confirmed");
                claim = result["claim_id"]
                    .as_str()
                    .expect("claim_id string")
                    .to_owned();
                let accepted = db
                    .sql_json(&format!(
                        "select jsonb_build_object('amount',amount,'total',total_amount,'currency',currency,'terms',terms,'sessions',(select count(*) from public.assignment_sessions where claim_id=c.id),'finite',(select bool_and(isfinite(starts_at) and isfinite(ends_at)) from public.assignment_sessions where claim_id=c.id))::text from public.job_claims c where id='{claim}'"
                    ))
                    .await?;
                let expected_accepted = json!({
                    "amount": 100,
                    "total": 100,
                    "currency": "EUR",
                    "terms": payload["terms"],
                    "sessions": 2,
                    "finite": true,
                });
                assert!(
                    json_eq_js(&accepted, &expected_accepted),
                    "accepted mismatch: {accepted} vs {expected_accepted}"
                );
                let expected = db
                    .sql_json(&format!(
                        "select jsonb_agg(jsonb_build_array(starts_at,ends_at) order by starts_at)::text from public.job_sessions where job_id='{job}'"
                    ))
                    .await?;
                let actual = db
                    .sql_json(&format!(
                        "select jsonb_agg(jsonb_build_array(starts_at,ends_at) order by starts_at)::text from public.assignment_sessions where claim_id='{claim}'"
                    ))
                    .await?;
                assert_eq!(actual, expected);
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "All five persisted scheduling surfaces reject nonfinite server writes, including published global events",
            || async {
                let run = db
                    .sql(&format!(
                        "select course_run_id from public.jobs where id='{job}'"
                    ))
                    .await?;
                let surfaces = [
                    ("course_sessions", "course_run_id", format!("'{run}'")),
                    ("job_sessions", "job_id", format!("'{job}'")),
                    (
                        "assignment_sessions",
                        "claim_id,lecturer_id",
                        format!("'{claim}','{PEER}'"),
                    ),
                    (
                        "personal_events",
                        "user_id,title",
                        format!("'{PEER}','Fictional direct event'"),
                    ),
                    (
                        "global_events",
                        "title,published",
                        "'Fictional published interval',true".to_owned(),
                    ),
                ];
                for (table, columns, values) in surfaces {
                    for (start, end) in [
                        ("-infinity", "2036-01-01T10:00Z"),
                        ("2038-01-01T08:00Z", "infinity"),
                    ] {
                        let err = db
                            .sql(&format!(
                                "insert into public.{table}({columns},starts_at,ends_at) values({values},'{start}','{end}')"
                            ))
                            .await
                            .expect_err(&format!("expected finite_interval for {table}"));
                        assert!(err.matches("finite_interval"), "{table}: {err}");
                    }
                }
                assert_eq!(
                    db.sql("select count(*) from pg_constraint where conname in ('course_sessions_finite_interval','job_sessions_finite_interval','assignment_sessions_finite_interval','personal_events_finite_interval','global_events_finite_interval','jobs_finite_claim_deadline') and convalidated")
                        .await?,
                    "6"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Course-run RPC preserves exact retained sessions, delivery and attendance history through schedule changes",
            || async {
                // Create fictional references through the same public RPC surface as the
                // application; the controlled authenticated actor still needs current AAL1.
                let organisation = db
                    .actor_with_aal(
                        ADMIN,
                        "aal1",
                        &format!(
                            "select public.save_organisation(null,{}::jsonb)",
                            q(&json!({
                                "name": "Fictional precision academy",
                                "time_zone": "Europe/Berlin",
                            })
                            .to_string())
                        ),
                    )
                    .await?;
                let template = db
                    .actor_with_aal(
                        ADMIN,
                        "aal1",
                        &format!(
                            "select public.save_course_template(null,{}::jsonb)",
                            q(&json!({
                                "title": "Fictional precise course",
                                "topic_ids": [],
                            })
                            .to_string())
                        ),
                    )
                    .await?;
                let initial = json!({
                    "template_id": template,
                    "organisation_id": organisation,
                    "time_zone": "Europe/Berlin",
                    "delivery_type": "online",
                    "venue": "Original fictional venue",
                    "published": true,
                    "archived": false,
                    "sessions": [
                        {
                            "starts_at": "2030-10-27T02:30:37.123456+02:00",
                            "ends_at": "2030-10-27T02:30:42.654321+01:00",
                        },
                    ],
                });
                let save_run = |id: Option<&str>, values: Value| {
                    let db = db.clone();
                    let id_sql = id.map_or_else(|| "null".to_owned(), q);
                    let stmt = format!(
                        "select public.save_course_run({id_sql},{}::jsonb)",
                        q(&values.to_string())
                    );
                    async move { db.actor_with_aal(ADMIN, "aal1", &stmt).await }
                };
                let run = save_run(None, initial.clone()).await?;
                let stored_intervals = || {
                    let db = db.clone();
                    let run = run.clone();
                    async move {
                        let raw = db
                            .actor_with_aal(
                                ADMIN,
                                "aal1",
                                &format!(
                                    "select jsonb_agg(jsonb_build_object(\n              'starts_at',to_char(starts_at at time zone 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),\n              'ends_at',to_char(ends_at at time zone 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),\n              'berlin_start',to_char(starts_at at time zone 'Europe/Berlin','YYYY-MM-DD\"T\"HH24:MI'),\n              'berlin_end',to_char(ends_at at time zone 'Europe/Berlin','YYYY-MM-DD\"T\"HH24:MI'),\n              'microseconds',extract(epoch from (ends_at-starts_at))*1000000\n            ) order by starts_at,ends_at)::text from public.course_sessions where course_run_id={}",
                                    q(&run)
                                ),
                            )
                            .await?;
                        Ok::<Value, QaError>(serde_json::from_str(&raw)?)
                    }
                };
                let folded = json!([
                    {
                        "starts_at": "2030-10-27T00:30:37.123456Z",
                        "ends_at": "2030-10-27T01:30:42.654321Z",
                        "berlin_start": "2030-10-27T02:30",
                        "berlin_end": "2030-10-27T02:30",
                        "microseconds": 3605530865_i64,
                    },
                ]);
                let actual_folded = stored_intervals().await?;
                assert!(
                    json_eq_js(&actual_folded, &folded),
                    "folded mismatch: {actual_folded} vs {folded}"
                );

                let mut amended = initial.clone();
                amended["venue"] = json!("Amended fictional venue");
                assert_eq!(save_run(Some(&run), amended).await?, run);
                let actual_amended = stored_intervals().await?;
                assert!(
                    json_eq_js(&actual_amended, &folded),
                    "amended folded mismatch: {actual_amended} vs {folded}"
                );
                let run_meta: Value = serde_json::from_str(
                    &db.actor_with_aal(
                        ADMIN,
                        "aal1",
                        &format!(
                            "select jsonb_build_object('venue',venue,'zone',time_zone,'published',published)::text from public.course_runs where id={}",
                            q(&run)
                        ),
                    )
                    .await?,
                )?;
                assert_eq!(
                    run_meta,
                    json!({
                        "zone": "Europe/Berlin",
                        "venue": "Amended fictional venue",
                        "published": true,
                    })
                );

                let one_microsecond_session = json!({
                    "starts_at": "2030-04-01T07:00:00.000000Z",
                    "ends_at": "2030-04-01T07:00:00.000001Z",
                });
                let mut one_microsecond = initial.clone();
                one_microsecond["venue"] = json!("One-microsecond fictional fixture");
                one_microsecond["sessions"] = json!([one_microsecond_session.clone()]);
                assert_eq!(save_run(Some(&run), one_microsecond.clone()).await?, run);
                let actual_one_us = stored_intervals().await?;
                let expected_one_us = json!([
                    {
                        "starts_at": "2030-04-01T07:00:00.000000Z",
                        "ends_at": "2030-04-01T07:00:00.000001Z",
                        "berlin_start": "2030-04-01T09:00",
                        "berlin_end": "2030-04-01T09:00",
                        "microseconds": 1,
                    },
                ]);
                assert!(
                    json_eq_js(&actual_one_us, &expected_one_us),
                    "one microsecond mismatch: {actual_one_us} vs {expected_one_us}"
                );

                // Metadata updates and schedule validation share one transaction.
                let snapshot = || {
                    let db = db.clone();
                    let stmt = format!(
                        "select jsonb_build_object(\n          'run',(select to_jsonb(r) from public.course_runs r where r.id={run_q}),\n          'sessions',(select jsonb_agg(to_jsonb(s) order by s.id) from public.course_sessions s where s.course_run_id={run_q}),\n          'audit',(select coalesce(jsonb_agg(to_jsonb(a) order by a.id),'[]'::jsonb) from public.audit_events a where a.resource_id={run_q})\n        )::text",
                        run_q = q(&run),
                    );
                    async move { db.sql(&stmt).await }
                };
                let before = snapshot().await?;
                for ends_at in [
                    "2030-10-28T01:00:00.000001Z",
                    "2030-10-28T01:00:00.000000Z",
                ] {
                    let mut invalid = one_microsecond.clone();
                    invalid["venue"] = json!("Rejected metadata must roll back");
                    invalid["published"] = json!(false);
                    invalid["sessions"] = json!([
                        initial["sessions"][0].clone(),
                        {
                            "starts_at": "2030-10-28T01:00:00.000001Z",
                            "ends_at": ends_at,
                        },
                    ]);
                    let err = save_run(Some(&run), invalid)
                        .await
                        .expect_err("expected Invalid or overlapping sessions");
                    assert!(err.matches("Invalid or overlapping sessions"), "{err}");
                    assert_eq!(snapshot().await?, before);
                }

                let mut without_sessions = one_microsecond.clone();
                without_sessions["venue"] =
                    json!("A missing schedule must leave the saved course intact");
                if let Some(obj) = without_sessions.as_object_mut() {
                    obj.remove("sessions");
                }
                let mut null_sessions = without_sessions.clone();
                null_sessions["sessions"] = Value::Null;
                for invalid_payload in [without_sessions, null_sessions] {
                    let err = save_run(Some(&run), invalid_payload)
                        .await
                        .expect_err("expected One to sixty sessions required");
                    assert!(err.matches("One to sixty sessions required"), "{err}");
                    assert_eq!(snapshot().await?, before);
                }

                let folded_session = initial["sessions"][0].clone();
                let mut history_payload = initial.clone();
                history_payload["sessions"] =
                    json!([folded_session.clone(), one_microsecond_session.clone()]);
                let history_run = save_run(None, history_payload).await?;
                let session_id = |slot: &Value| {
                    let db = db.clone();
                    let history_run = history_run.clone();
                    let starts = slot["starts_at"].as_str().expect("starts_at").to_owned();
                    let ends = slot["ends_at"].as_str().expect("ends_at").to_owned();
                    async move {
                        db.sql(&format!(
                            "select id from public.course_sessions\n              where course_run_id={}\n                and starts_at={}::timestamptz\n                and ends_at={}::timestamptz",
                            q(&history_run),
                            q(&starts),
                            q(&ends),
                        ))
                        .await
                    }
                };
                let retained_id = session_id(&folded_session).await?;
                let replaced_id = session_id(&one_microsecond_session).await?;
                db.sql(&format!(
                    "insert into private.training_course_delivery(course_run_id,defaults,overrides_enabled)\n              values({},'{{\"mode\":\"online\",\"meeting_url\":\"https://classroom.example.invalid/check\"}}',true);\n              insert into private.training_session_delivery(course_session_id,config)\n              values({},'{{\"teaching_instructions\":\"Retained fictional instructions\"}}');",
                    q(&history_run),
                    q(&retained_id),
                ))
                .await?;

                let mut changed = one_microsecond_session.clone();
                changed["ends_at"] = json!("2030-04-01T07:00:00.000002Z");
                let mut revised = initial.clone();
                revised["sessions"] = json!([
                    changed.clone(),
                    {
                        "starts_at": folded[0]["starts_at"].clone(),
                        "ends_at": folded[0]["ends_at"].clone(),
                    },
                ]);
                assert_eq!(save_run(Some(&history_run), revised.clone()).await?, history_run);
                assert_eq!(session_id(&folded_session).await?, retained_id);
                assert_eq!(session_id(&one_microsecond_session).await?, "");
                assert_ne!(session_id(&changed).await?, replaced_id);
                assert_eq!(
                    db.sql(&format!(
                        "select config->>'teaching_instructions' from private.training_session_delivery\n              where course_session_id={}",
                        q(&retained_id),
                    ))
                    .await?,
                    "Retained fictional instructions"
                );

                let learner = "b5000000-0000-4000-8000-000000000005";
                db.sql(&format!(
                    "insert into auth.users(id,email) values({},'time-learner@example.invalid');\n              insert into public.user_roles(user_id,role) values({},'participant');\n              insert into public.course_enrolments(course_run_id,user_id,enrolled_by)\n              values({},{},{});\n              insert into private.course_attendance_audit(session_id,user_id,actor_id,new_state,reason)\n              values({},{},{},'{{\"state\":\"attended\",\"minutes\":1,\"version\":1}}','Fictional attendance record');",
                    q(learner),
                    q(learner),
                    q(&history_run),
                    q(learner),
                    q(ADMIN),
                    q(&retained_id),
                    q(learner),
                    q(ADMIN),
                ))
                .await?;
                let mut reordered = revised.clone();
                reordered["sessions"] = json!([one_microsecond_session.clone(), folded_session.clone()]);
                assert_eq!(save_run(Some(&history_run), reordered).await?, history_run);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.course_attendance_audit\n              where session_id={}",
                        q(&retained_id),
                    ))
                    .await?,
                    "1"
                );
                let mut drop_retained = revised;
                drop_retained["sessions"] = json!([one_microsecond_session]);
                let err = save_run(Some(&history_run), drop_retained)
                    .await
                    .expect_err("expected 23503");
                assert!(err.matches("23503"), "{err}");
                assert_eq!(session_id(&folded_session).await?, retained_id);
                assert_eq!(session_id(&changed).await?, "");
                Ok(())
            },
        )
        .await?;

        println!(
            "\n{checks} finite-schedule PostgreSQL checks passed (API rollback, exact course precision, private intervals, validated constraints and old-data refusal)."
        );
        Ok(())
    })
    .await
    .expect("db_schedule_finite failed");
}

#[tokio::test]
async fn db_schedule_legacy() {
    if !qa::require_portal_test_mode("db_schedule_legacy") {
        return;
    }

    with_test_database(
        "schedule_legacy",
        TestDatabaseOptions::migrations_through("20261115155208"),
        |db| async move {
            let migration = read_migration_text("20261115180559_finite_schedule_intervals.sql")?;
            let payload = base_payload();
            let mut checks: usize = 0;

            db.apply_password_only_permission_policy().await?;
            seed(&db).await?;

            let job = db
                .actor_with_aal(
                    ADMIN,
                    "aal1",
                    &format!("select public.create_job({}::jsonb)", q(&payload.to_string())),
                )
                .await?;
            let claim: Value = serde_json::from_str(
                &db.actor(
                    TEACHER,
                    &format!("select public.claim_job('{job}','{REQUEST}',1)"),
                )
                .await?,
            )?;
            db.actor(
                PEER,
                &format!(
                    "insert into public.personal_events(user_id,title,starts_at,ends_at) values('{PEER}','Fictional legacy invalid interval','2037-01-01T08:00Z','infinity')"
                ),
            )
            .await?;

            run_check(
                &mut checks,
                "Migration refuses preexisting nonfinite data atomically, preserving prior accepted work and requiring explicit review",
                || async {
                    let snapshot_sql = "select jsonb_build_object('claims',(select jsonb_agg(to_jsonb(c)) from public.job_claims c),'assignments',(select jsonb_agg(to_jsonb(a)) from public.assignment_sessions a),'private',(select jsonb_agg(to_jsonb(e)) from public.personal_events e))::text";
                    let before = db.sql(snapshot_sql).await?;
                    let err = db.sql(migration).await.expect_err("expected finite_interval");
                    assert!(err.matches("finite_interval"), "{err}");
                    assert_eq!(db.sql(snapshot_sql).await?, before);
                    assert_eq!(
                        db.sql("select count(*) from pg_constraint where conname in ('course_sessions_finite_interval','job_sessions_finite_interval','assignment_sessions_finite_interval','personal_events_finite_interval','global_events_finite_interval','jobs_finite_claim_deadline')")
                            .await?,
                        "0"
                    );
                    assert_eq!(claim["status"], "confirmed");
                    Ok(())
                },
            )
            .await?;

            println!(
                "\n{checks} legacy finite-schedule PostgreSQL check passed."
            );
            Ok(())
        },
    )
    .await
    .expect("db_schedule_legacy failed");
}
