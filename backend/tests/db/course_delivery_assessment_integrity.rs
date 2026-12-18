//! Ported from `scripts/course-delivery-assessment-integrity-db-tests.mjs`.
//! Verifies row-lock ordering, marketplace administrator preparation, role
//! transitions, and PDF exam re-enrolment isolation.

use std::process::Stdio;
use std::str::FromStr;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sqlx::{Connection, Executor, PgConnection, Row, postgres::PgConnectOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{collect_utf8, random_uuid};

enum HolderBackend {
    Docker {
        child: Box<Child>,
        stdin: Option<ChildStdin>,
        stderr_task: JoinHandle<Result<String, QaError>>,
    },
    Sqlx {
        release_tx: oneshot::Sender<()>,
        done_rx: oneshot::Receiver<Result<(), QaError>>,
    },
}

impl HolderBackend {
    async fn start(db: &TestDatabase, holder_tag: &str, lock: &str) -> Result<Self, QaError> {
        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            let setup_sql = format!(
                "begin;set local application_name={};set local statement_timeout='10s';set local idle_in_transaction_session_timeout='15s';",
                q(holder_tag)
            );
            conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(setup_sql)))
                .await?;
            let row = timeout(
                Duration::from_secs(10),
                conn.fetch_one(sqlx::raw_sql(sqlx::AssertSqlSafe(lock.to_owned()))),
            )
            .await
            .map_err(|_| QaError::new("Hold timeout"))??;
            let held: String = row.try_get(0)?;
            assert_eq!(held, "held");
            let (release_tx, release_rx) = oneshot::channel::<()>();
            let (done_tx, done_rx) = oneshot::channel::<Result<(), QaError>>();
            tokio::spawn(async move {
                let _ = release_rx.await;
                let res = conn
                    .execute("rollback;")
                    .await
                    .map(|_| ())
                    .map_err(QaError::from);
                let _ = conn.close().await;
                let _ = done_tx.send(res);
            });
            return Ok(Self::Sqlx {
                release_tx,
                done_rx,
            });
        }

        let mut child = Command::new("docker")
            .args([
                "exec",
                "-i",
                db.container(),
                "psql",
                "-U",
                "postgres",
                "-d",
                db.database(),
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| QaError::new("Failed to open holder psql stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| QaError::new("Failed to open holder psql stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| QaError::new("Failed to open holder psql stderr"))?;

        let stderr_task = tokio::spawn(collect_utf8(stderr));
        let mut lines = BufReader::new(stdout).lines();

        stdin
            .write_all(
                format!(
                    "begin;set local application_name={};\n      set local statement_timeout='10s';set local idle_in_transaction_session_timeout='15s';\n      {lock};\n",
                    q(holder_tag)
                )
                .as_bytes(),
            )
            .await?;
        stdin.flush().await?;

        let first = lines
            .next_line()
            .await?
            .ok_or_else(|| QaError::new("holder closed before yielding held"))?;
        assert_eq!(first, "held");

        Ok(Self::Docker {
            child: Box::new(child),
            stdin: Some(stdin),
            stderr_task,
        })
    }

    async fn close(self) -> Result<(), QaError> {
        match self {
            Self::Sqlx {
                release_tx,
                done_rx,
            } => {
                let _ = release_tx.send(());
                done_rx
                    .await
                    .map_err(|_| QaError::new("Held sqlx task cancelled"))?
            }
            Self::Docker {
                mut child,
                mut stdin,
                stderr_task,
            } => {
                if let Some(mut s) = stdin.take() {
                    let _ = s.write_all(b"rollback;\n\\q\n").await;
                    let _ = s.shutdown().await;
                }
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                assert_eq!(
                    status.code(),
                    Some(0),
                    "Fixture lock transaction must close cleanly: {err_text}"
                );
                Ok(())
            }
        }
    }
}

/// The holder only locks fictional fixture rows and always rolls back. Confirm
/// the PostgreSQL dependency before probing any other row.
async fn while_writer_waits(
    db: &Arc<TestDatabase>,
    lock: &str,
    caller: &str,
    write: &str,
    probe: Option<&str>,
) -> Result<String, QaError> {
    let holder_tag = random_uuid();
    let writer_tag = random_uuid();
    let holder = HolderBackend::start(db, &holder_tag, lock).await?;

    let settled = Arc::new(AtomicBool::new(false));
    let settled_flag = Arc::clone(&settled);
    let db_writer = Arc::clone(db);
    let caller_owned = caller.to_owned();
    let writer_stmt = format!(
        "set local application_name={};\n      set local statement_timeout='12s';{write}",
        q(&writer_tag)
    );
    let writer_handle = tokio::spawn(async move {
        let res = db_writer.actor(&caller_owned, &writer_stmt).await;
        settled_flag.store(true, Ordering::Release);
        res
    });

    let check_res: Result<(), QaError> = async {
        let mut observed = false;
        let deadline = Instant::now() + Duration::from_millis(7000);
        while !observed && !settled.load(Ordering::Acquire) && Instant::now() < deadline {
            observed = db
                .sql(&format!(
                    "select exists(
        select 1 from pg_stat_activity waiter join pg_stat_activity holder
          on holder.pid=any(pg_blocking_pids(waiter.pid))
        where waiter.datname=current_database() and waiter.application_name={}
          and holder.application_name={}
      )",
                    q(&writer_tag),
                    q(&holder_tag),
                ))
                .await?
                == "t";
            if !observed {
                sleep(Duration::from_millis(25)).await;
            }
        }
        assert!(
            observed,
            "Writer must wait on the exact held PostgreSQL row"
        );
        if let Some(probe_sql) = probe {
            assert_eq!(db.sql(probe_sql).await?, "available");
        }
        Ok(())
    }
    .await;

    let close_res = holder.close().await;
    let writer_res = writer_handle
        .await
        .map_err(|e| QaError::new(format!("writer task panicked: {e}")))?;

    check_res?;
    close_res?;
    writer_res
}

fn interval_json(day: &str) -> Value {
    json!({
        "starts_at": format!("2040-01-{day}T08:00:00Z"),
        "ends_at": format!("2040-01-{day}T09:00:00Z"),
    })
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_course_delivery_assessment_integrity() {
    if !require_portal_test_mode("db_course_delivery_assessment_integrity") {
        return;
    }

    with_default_test_database("course_delivery_assessment", |db| async move {
        let planner = random_uuid();
        let teacher = random_uuid();
        let admin_only = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      ({},'fictional-planner@example.invalid',now()),({},'fictional-teacher@example.invalid',now()),
      ({},'fictional-admin@example.invalid',now());
      insert into public.user_roles(user_id,role) values({},'admin'),({},'lecturer'),({},'admin');",
            q(&planner),
            q(&teacher),
            q(&admin_only),
            q(&planner),
            q(&teacher),
            q(&admin_only),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&teacher], true).await?;

        struct CourseFixture {
            job: String,
            run: String,
            org: String,
        }

        let make = |label: &str, day: &str, status: &str| {
            let db = db.clone();
            let planner = planner.clone();
            let payload = json!({
                "title": label,
                "customer_name": "Fictional practice organisation",
                "delivery_type": "onsite",
                "location": "Fictional room A",
                "time_zone": "Europe/Berlin",
                "status": status,
                "amount": 100,
                "total_amount": 100,
                "currency": "EUR",
                "rate_unit": "fixed_total",
                "terms": "Fictional accepted terms",
                "requires_contract": false,
                "topic_ids": [],
                "sessions": [interval_json(day)],
            });
            async move {
                let job = db
                    .actor(
                        &planner,
                        &format!("select public.create_job({}::jsonb)", q(&payload.to_string())),
                    )
                    .await?;
                let row = db
                    .sql(&format!(
                        "select run.id,run.organisation_id from public.jobs job join public.course_runs run on run.id=job.course_run_id where job.id={}",
                        q(&job),
                    ))
                    .await?;
                let (run, org) = row
                    .split_once('|')
                    .ok_or_else(|| QaError::new("expected run|org"))?;
                Ok::<CourseFixture, QaError>(CourseFixture {
                    job,
                    run: run.to_owned(),
                    org: org.to_owned(),
                })
            }
        };

        let claim = |who: &str, job: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let job = job.to_owned();
            async move {
                let offered = db
                    .actor(
                        &who,
                        &format!(
                            "select item->>'terms_version' from jsonb_array_elements(public.job_offers()) item where item->>'id'={}",
                            q(&job),
                        ),
                    )
                    .await?;
                assert!(
                    !offered.is_empty() && offered.bytes().all(|b| b.is_ascii_digit()),
                    "offered terms_version must match /^\\d+$/, got {offered:?}"
                );
                let outcome = db
                    .actor_json(
                        &who,
                        &format!(
                            "select public.claim_job({},{},{offered})",
                            q(&job),
                            q(&random_uuid()),
                        ),
                    )
                    .await?;
                assert_eq!(outcome["status"], "confirmed");
                Ok::<(), QaError>(())
            }
        };

        let view = |run: &str, who: &str, settings: &str| {
            let db = db.clone();
            let run = run.to_owned();
            let who = who.to_owned();
            let settings = settings.to_owned();
            async move {
                let rows = db
                    .actor_json(&who, &format!("{settings}select public.course_readiness({})", q(&run)))
                    .await?;
                rows.as_array()
                    .and_then(|arr| arr.first())
                    .cloned()
                    .ok_or_else(|| QaError::new("course_readiness returned empty array"))
            }
        };

        let confirm = |run: &str, settings: &str| {
            let db = db.clone();
            let planner = planner.clone();
            let run = run.to_owned();
            let settings = settings.to_owned();
            async move {
                db.actor(
                    &planner,
                    &format!(
                        "{settings}select public.confirm_course_sessions({},0,{})",
                        q(&run),
                        q(&random_uuid()),
                    ),
                )
                .await
            }
        };

        let save_task = |run: &str, task: Option<&str>, values: &Value, version: i64, request: &str| {
            let db = db.clone();
            let planner = planner.clone();
            let task_sql = match task {
                Some(t) => q(t),
                None => "null".to_owned(),
            };
            let stmt = format!(
                "select public.save_readiness_task({},{task_sql},
      {}::jsonb,{version},{})",
                q(run),
                q(&values.to_string()),
                q(request),
            );
            async move { db.actor(&planner, &stmt).await }
        };

        let open = make(
            "Fictional administrator marketplace course",
            "05",
            "published",
        )
        .await?;
        claim(&admin_only, &open.job).await?;
        confirm(
            &open.run,
            "set local timezone='UTC';set local datestyle='ISO, YMD';",
        )
        .await?;
        let admin_only_checked = view(&open.run, &admin_only, "").await?;
        assert_eq!(admin_only_checked["staffed"], true);
        assert_eq!(admin_only_checked["settings"]["sessions_confirmed"], true);
        assert_eq!(
            db.sql(&format!("select private.lecturer_user({})", q(&admin_only)))
                .await?,
            "f"
        );
        let admin_day = admin_only_checked["prepared_days"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|d| d["lecturer_id"].as_str() == Some(&admin_only))
            })
            .cloned()
            .ok_or_else(|| QaError::new("expected adminDay"))?;
        db.actor(
            &admin_only,
            &format!(
                "select public.mark_course_day_prepared({},{},{})",
                q(&open.run),
                q(admin_day["day"].as_str().unwrap_or_default()),
                q(admin_day["schedule_key"].as_str().unwrap_or_default()),
            ),
        )
        .await?;
        assert_eq!(
            view(&open.run, &admin_only, "").await?["prepared_days"][0]["prepared"],
            true
        );
        let zone = "set local timezone='Europe/Berlin';set local datestyle='German, DMY';";
        assert_eq!(
            view(&open.run, &planner, zone).await?["settings"]["sessions_confirmed"],
            true
        );
        println!(
            "PASS Marketplace administrator preparation and confirmed schedule survive different database display settings"
        );

        let invited = make("Fictional priority course", "08", "draft").await?;
        let plan = json!({
            "audience": "priority",
            "opens_at": null,
            "selection_ends_at": "2040-01-03T00:00:00Z",
            "lecturer_ids": [teacher],
        });
        let plan_status = db
            .actor_json(
                &planner,
                &format!(
                    "select public.job_publication_action({},'schedule',1,{},{}::jsonb)",
                    q(&invited.job),
                    q(&random_uuid()),
                    q(&plan.to_string()),
                ),
            )
            .await?;
        assert_eq!(plan_status["state"], "active");
        claim(&teacher, &invited.job).await?;
        confirm(&invited.run, zone).await?;
        db.actor(
            &planner,
            &format!(
                "select public.set_company_premium({},true,0,{})",
                q(&invited.org),
                q(&random_uuid()),
            ),
        )
        .await?;
        let before = view(&invited.run, &planner, "").await?;
        assert_eq!(before["staffed"], true);
        assert_eq!(before["settings"]["sessions_confirmed"], true);
        let day = before["prepared_days"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|d| d["lecturer_id"].as_str() == Some(&teacher))
            })
            .cloned()
            .ok_or_else(|| QaError::new("expected teacher day"))?;
        db.actor(
            &teacher,
            &format!(
                "select public.mark_course_day_prepared({},{},{})",
                q(&invited.run),
                q(day["day"].as_str().unwrap_or_default()),
                q(day["schedule_key"].as_str().unwrap_or_default()),
            ),
        )
        .await?;

        let values = json!({
            "title": "Fictional readiness task",
            "responsible_user_id": teacher,
            "required": true,
            "due_at": null,
            "archived": false,
        });
        let task_request = random_uuid();
        let task = save_task(&invited.run, None, &values, 0, &task_request).await?;

        let exam_window = json!({
            "title": "Fictional assessment",
            "opens_at": "2040-01-08T08:10:00Z",
            "closes_at": "2040-01-08T08:40:00Z",
            "pass_percent": 60,
            "questions": [{ "prompt": "Fictional question", "max_points": 10 }],
        });
        let exam = while_writer_waits(
            &db,
            &format!("select 'held' from public.jobs where id={} for update", q(&invited.job)),
            &teacher,
            &format!(
                "select public.course_text_exam_action({},'save_exam',null,0,{}::jsonb)",
                q(&invited.run),
                q(&exam_window.to_string()),
            ),
            Some(&format!(
                "select 'available' from public.course_runs where id={} for no key update nowait",
                q(&invited.run),
            )),
        )
        .await?;
        assert_eq!(exam, "1");
        println!(
            "PASS Assigned text exam author waits for the linked offer before acquiring the course row"
        );

        db.actor(
            &planner,
            &format!(
                "select public.set_account_roles_checked({},array['management'],array['lecturer'])",
                q(&teacher),
            ),
        )
        .await?;
        assert_eq!(
            db.sql(&format!("select private.lecturer_user({})", q(&teacher)))
                .await?,
            "f"
        );
        let after = view(&invited.run, &planner, "").await?;
        assert_eq!(after["staffed"], false);
        assert_eq!(after["settings"]["sessions_confirmed"], false);
        assert!(
            !after["prepared_days"]
                .as_array()
                .ok_or_else(|| QaError::new("after.prepared_days missing"))?
                .iter()
                .any(|d| d["lecturer_id"].as_str() == Some(&teacher))
        );
        assert!(
            !after["responsible_people"]
                .as_array()
                .ok_or_else(|| QaError::new("after.responsible_people missing"))?
                .iter()
                .any(|p| p["id"].as_str() == Some(&teacher))
        );
        assert_eq!(
            view(&invited.run, &teacher, "").await?["can_acknowledge"],
            false
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_prepared_days
    where course_run_id={} and lecturer_id={}",
                q(&invited.run),
                q(&teacher),
            ))
            .await?,
            "1"
        );
        assert_eq!(save_task(&invited.run, None, &values, 0, &task_request).await?, task);
        assert_rejects(
            save_task(&invited.run, None, &values, 0, &random_uuid()).await,
            "22023",
        );
        let mut archived_values = values.clone();
        archived_values["archived"] = Value::Bool(true);
        assert_eq!(
            save_task(&invited.run, Some(&task), &archived_values, 1, &random_uuid()).await?,
            task
        );
        assert!(
            !view(&invited.run, &planner, "").await?["tasks"]
                .as_array()
                .ok_or_else(|| QaError::new("tasks missing"))?
                .iter()
                .any(|t| t["id"].as_str() == Some(&task))
        );
        println!(
            "PASS Role change removes current preparation while retaining the historical receipt and manager task cleanup"
        );

        let learner = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({},'fictional-learner@example.invalid',now());
      insert into public.user_roles(user_id,role) values({},'participant');",
            q(&learner),
            q(&learner),
        ))
        .await?;
        let learner_id = db
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&learner),
            ))
            .await?;
        db.actor(
            &planner,
            &format!(
                "select public.request_company_participant_link({},{},{})",
                q(&invited.org),
                q(&learner_id),
                q(&random_uuid()),
            ),
        )
        .await?;
        let invitations = db
            .actor_json(&learner, "select public.my_company_participant_invitations()")
            .await?;
        let inv_arr = invitations
            .as_array()
            .ok_or_else(|| QaError::new("invitations missing"))?;
        assert_eq!(inv_arr.len(), 1);
        let inv_ver = inv_arr[0]["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("invitation version missing"))?;
        db.actor(
            &learner,
            &format!(
                "select public.accept_company_participant_invitation({},{inv_ver},{})",
                q(&invited.org),
                q(&random_uuid()),
            ),
        )
        .await?;
        db.actor(
            &planner,
            &format!(
                "select public.manage_course_enrolment({},{},'enrolled')",
                q(&invited.run),
                q(&learner),
            ),
        )
        .await?;
        db.actor(
            &planner,
            &format!(
                "select public.course_text_exam_action({},'publish',null,1,'{{}}')",
                q(&invited.run),
            ),
        )
        .await?;
        db.sql(&format!(
            "update private.course_text_exam_versions set opens_at=clock_timestamp()-interval '1 minute',closes_at=clock_timestamp()+interval '5 minutes'
    where run_id={} and revision=1",
            q(&invited.run),
        ))
        .await?;
        db.actor(
            &learner,
            &format!(
                "select public.course_text_exam_action({},'submit',1,0,'{{\"answers\":[\"Fictional answer\"]}}')",
                q(&invited.run),
            ),
        )
        .await?;
        db.sql(&format!(
            "update private.course_text_exam_versions set closes_at=clock_timestamp()-interval '1 second'
    where run_id={} and revision=1",
            q(&invited.run),
        ))
        .await?;
        let review = json!({
            "rows": [{ "learner_id": learner, "expected_revision": 0, "points": [8] }],
        });
        assert_eq!(
            while_writer_waits(
                &db,
                &format!(
                    "select 'held' from private.company_participant_memberships
      where organisation_id={} and user_id={} for update",
                    q(&invited.org),
                    q(&learner),
                ),
                &planner,
                &format!(
                    "select public.course_text_exam_action({},'import_reviews',1,0,{}::jsonb)",
                    q(&invited.run),
                    q(&review.to_string()),
                ),
                Some(&format!(
                    "select 'available' from public.course_enrolments
      where course_run_id={} and user_id={} for no key update nowait",
                    q(&invited.run),
                    q(&learner),
                )),
            )
            .await?,
            "1"
        );
        println!("PASS Reviewed text exam import pins company membership before enrolment");

        let attendance_run = random_uuid();
        let attendance_slot = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id,published) select {},template_id,organisation_id,true
    from public.course_runs where id={};
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
    ({},{},now()-interval '2 hours',now()-interval '1 hour');",
            q(&attendance_run),
            q(&invited.run),
            q(&attendance_slot),
            q(&attendance_run),
        ))
        .await?;
        db.actor(
            &planner,
            &format!(
                "select public.manage_course_enrolment({},{},'enrolled')",
                q(&attendance_run),
                q(&learner),
            ),
        )
        .await?;
        let attendance_raw = while_writer_waits(
            &db,
            &format!(
                "select 'held' from public.course_enrolments
      where course_run_id={} and user_id={} for update",
                q(&attendance_run),
                q(&learner),
            ),
            &planner,
            &format!(
                "select public.save_course_session_attendance({},{},
      {},'present',null,null,'','',0)",
                q(&attendance_run),
                q(&attendance_slot),
                q(&learner),
            ),
            None,
        )
        .await?;
        let attendance: Value = serde_json::from_str(&attendance_raw)?;
        assert_eq!(
            attendance,
            json!({ "status": "present", "version": 1, "minutes": 60 })
        );
        println!("PASS Internal attendance waits for the exact target enrolment");

        let timed_run = random_uuid();
        let peer = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({},'fictional-peer@example.invalid',now());
      insert into public.user_roles(user_id,role) values({},'participant');
      insert into public.course_runs(id,template_id,organisation_id,published) select {},template_id,organisation_id,true
      from public.course_runs where id={};
      insert into public.course_sessions(course_run_id,starts_at,ends_at) values
      ({},now()+interval '2 hours',now()+interval '3 hours');",
            q(&peer),
            q(&peer),
            q(&timed_run),
            q(&invited.run),
            q(&timed_run),
        ))
        .await?;
        let peer_id = db
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&peer),
            ))
            .await?;
        db.actor(
            &planner,
            &format!(
                "select public.request_company_participant_link({},{},{})",
                q(&invited.org),
                q(&peer_id),
                q(&random_uuid()),
            ),
        )
        .await?;
        let peer_invites = db
            .actor_json(&peer, "select public.my_company_participant_invitations()")
            .await?;
        let peer_inv_ver = peer_invites[0]["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("peer invitation version missing"))?;
        db.actor(
            &peer,
            &format!(
                "select public.accept_company_participant_invitation({},{peer_inv_ver},{})",
                q(&invited.org),
                q(&random_uuid()),
            ),
        )
        .await?;

        let enrol = |user: &str, status: &str| {
            let db = db.clone();
            let planner = planner.clone();
            let stmt = format!(
                "select public.manage_course_enrolment({},{},{})",
                q(&timed_run),
                q(user),
                q(status),
            );
            async move { db.actor(&planner, &stmt).await }
        };
        enrol(&learner, "enrolled").await?;
        enrol(&peer, "enrolled").await?;
        db.actor(
            &planner,
            &format!(
                "select public.set_course_exam_required({},true,0)",
                q(&timed_run),
            ),
        )
        .await?;
        db.actor(
            &planner,
            &format!(
                "select public.save_course_exam_schedule({},'Fictional timed paper',now(),now()+interval '2 hours 5 minutes',now()+interval '2 hours 55 minutes',60,0)",
                q(&timed_run),
            ),
        )
        .await?;
        assert_eq!(
            db.actor(
                &planner,
                &format!(
                    "select public.set_course_exam_extra_time({},{},90,0)",
                    q(&timed_run),
                    q(&learner),
                ),
            )
            .await?,
            "1"
        );
        enrol(&learner, "removed").await?;
        db.sql(&format!(
            "update private.course_timed_exams set visible_from=now()-interval '3 hours',starts_at=now()-interval '2 hours',ends_at=now()-interval '30 minutes'
    where run_id={}",
            q(&timed_run),
        ))
        .await?;
        let grades_json = json!({ peer: 80 }).to_string();
        assert_eq!(
            db.actor(
                &planner,
                &format!(
                    "select public.save_course_exam_grades({},{}::jsonb,1,true)",
                    q(&timed_run),
                    q(&grades_json),
                ),
            )
            .await?,
            "t"
        );
        enrol(&learner, "enrolled").await?;
        let grade_state = db
            .actor_json(
                &learner,
                &format!("select public.course_exam_state({})", q(&timed_run)),
            )
            .await?;
        assert_eq!(grade_state["published"], true);
        assert_eq!(grade_state["open"], false);
        assert_eq!(grade_state["can_submit"], false);
        println!(
            "PASS Re-enrolment does not reopen a published PDF exam during a retained allowance"
        );

        Ok(())
    })
    .await
    .expect("db_course_delivery_assessment_integrity failed");
}
