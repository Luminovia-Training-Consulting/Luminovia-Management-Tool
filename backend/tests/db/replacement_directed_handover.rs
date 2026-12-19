//! Ported from `scripts/replacement-directed-handover-db-tests.mjs`.
//! Real directed/marketplace cross-RPC regression on the combined migrated
//! source. Both actual public handover APIs compete for one original claim;
//! observed database locks establish each winner order. Missing real module
//! prerequisites fail instead of silently skipping. No product SQL is imported
//! or accepted-main/native Auth status inferred from this SQL-only fixture.

use std::process::Stdio;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sqlx::{Connection, Either, PgConnection, Row, ValueRef, postgres::PgConnectOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{collect_utf8, random_uuid};

enum BarrierBackend {
    Sqlx {
        conn: PgConnection,
    },
    Docker {
        child: Box<Child>,
        stdin: ChildStdin,
        stderr_task: JoinHandle<Result<String, QaError>>,
    },
}

/// Holds only the real job row. The winning RPC first acquires its actual
/// lecturer advisory locks and blocks here; the losing RPC must then be
/// observed waiting on that exact winner PID. No business rows are changed.
struct JobBarrier {
    backend: Option<BarrierBackend>,
    released: bool,
}

impl JobBarrier {
    async fn open(db: &TestDatabase, job: &str, name: &str) -> Result<Self, QaError> {
        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        let lock_sql = format!(
            "begin;set local application_name={};set local idle_in_transaction_session_timeout='20s';select id from public.jobs where id={} for update;select 'barrier_ready';",
            q(name),
            q(job),
        );

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            let mut ready = false;
            {
                let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe(lock_sql)).fetch_many(&mut conn);
                while let Some(item) =
                    std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await
                {
                    if let Either::Right(row) = item?
                        && let Ok(raw) = row.try_get_raw(0)
                        && !raw.is_null()
                        && matches!(raw.as_str(), Ok("barrier_ready"))
                    {
                        ready = true;
                    }
                }
            }
            if !ready {
                let _ = conn.close().await;
                return Err(QaError::new(
                    "Job barrier did not acquire its actual row".to_owned(),
                ));
            }
            return Ok(Self {
                backend: Some(BarrierBackend::Sqlx { conn }),
                released: false,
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
            .ok_or_else(|| QaError::new("Failed to open job barrier stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| QaError::new("Failed to open job barrier stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| QaError::new("Failed to open job barrier stderr"))?;

        let stderr_task = tokio::spawn(collect_utf8(stderr));
        let mut reader = BufReader::new(stdout).lines();

        stdin.write_all(format!("{lock_sql}\n").as_bytes()).await?;
        stdin.flush().await?;

        let wait_ready = async {
            loop {
                match reader.next_line().await {
                    Ok(Some(line)) if line.trim() == "barrier_ready" => return Ok(()),
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        return Err(QaError::new(
                            "Job barrier closed before acquiring its actual row",
                        ));
                    }
                    Err(err) => return Err(QaError::from(err)),
                }
            }
        };

        if let Err(err) = timeout(Duration::from_millis(8000), wait_ready)
            .await
            .map_err(|_| QaError::new("Job barrier did not acquire its actual row"))
            .and_then(|r| r)
        {
            let _ = stdin.write_all(b"rollback;\n\\q\n").await;
            let _ = stdin.shutdown().await;
            drop(stdin);
            let _ = child.wait().await;
            let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
            return Err(QaError::new(format!(
                "Job barrier did not acquire its actual row: {}",
                if err_text.trim().is_empty() {
                    err.message
                } else {
                    err_text
                }
            )));
        }

        Ok(Self {
            backend: Some(BarrierBackend::Docker {
                child: Box::new(child),
                stdin,
                stderr_task,
            }),
            released: false,
        })
    }

    async fn release(&mut self) -> Result<(), QaError> {
        if self.released {
            return Ok(());
        }
        self.released = true;
        let Some(backend) = self.backend.take() else {
            return Ok(());
        };
        match backend {
            BarrierBackend::Sqlx { mut conn } => {
                let mut res = Ok(());
                {
                    let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe("commit;".to_owned()))
                        .fetch_many(&mut conn);
                    while let Some(item) =
                        std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await
                    {
                        if let Err(err) = item {
                            res = Err(QaError::from(err));
                            break;
                        }
                    }
                }
                let _ = conn.close().await;
                res
            }
            BarrierBackend::Docker {
                mut child,
                mut stdin,
                stderr_task,
            } => {
                let _ = stdin.write_all(b"commit;\n\\q\n").await;
                let _ = stdin.shutdown().await;
                drop(stdin);
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                if !status.success() {
                    return Err(QaError::new(if err_text.trim().is_empty() {
                        format!("Lock barrier exited {}", status.code().unwrap_or(-1))
                    } else {
                        err_text
                    }));
                }
                Ok(())
            }
        }
    }
}

fn json_scalar_string(value: &Value) -> Result<String, QaError> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        other => Err(QaError::new(format!(
            "Expected scalar JSON value, got {other}"
        ))),
    }
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[String],
    aal: &str,
    application_name: Option<&str>,
) -> Result<Value, QaError> {
    let prefix = match application_name {
        Some(app) => format!(
            "set local application_name={};set local statement_timeout='15s';",
            q(app)
        ),
        None => String::new(),
    };
    let result = db
        .actor_with_aal(
            who,
            aal,
            &format!("{prefix}select public.{name}({})", args.join(",")),
        )
        .await?;
    Ok(serde_json::from_str(&result).unwrap_or(Value::String(result)))
}

async fn observe(db: &TestDatabase, query: &str, message: &str) -> Result<(), QaError> {
    let deadline = Instant::now() + Duration::from_millis(8000);
    while Instant::now() < deadline {
        if db.sql(query).await? == "t" {
            return Ok(());
        }
        sleep(Duration::from_millis(20)).await;
    }
    Err(QaError::new(message))
}

struct RaceFixture {
    job: String,
    claim: String,
    rooms: Vec<Value>,
    market_offer: String,
    directed_offer: String,
    market: Value,
    directed: Value,
    original_accepted: Value,
    original_ledger: String,
    sessions: String,
    market_lecturer: String,
    directed_lecturer: String,
    market_key: String,
    directed_key: String,
}

impl RaceFixture {
    async fn call_candidate(
        &self,
        db: &TestDatabase,
        side: &str,
        app_name: Option<&str>,
    ) -> Result<Value, QaError> {
        if side == "market" {
            let version = json_scalar_string(&self.market["version"])?;
            let terms_version = json_scalar_string(&self.market["quote"]["terms_version"])?;
            rpc(
                db,
                &self.market_lecturer,
                "claim_replacement",
                &[
                    q(&self.market_offer),
                    version,
                    terms_version,
                    q(&self.market_key),
                ],
                "aal1",
                app_name,
            )
            .await
        } else {
            let quote_hash = json_scalar_string(&self.directed["quote_hash"])?;
            rpc(
                db,
                &self.directed_lecturer,
                "respond_job_substitution",
                &[
                    q(&self.directed_offer),
                    q("accept"),
                    q(&quote_hash),
                    q(&self.directed_key),
                    "true".to_owned(),
                ],
                "aal1",
                app_name,
            )
            .await
        }
    }
}

#[tokio::test]
async fn db_replacement_directed_handover() {
    if !qa::require_portal_test_mode("db_replacement_directed_handover") {
        return;
    }

    with_default_test_database("directed_market_race", |db| async move {
        // Missing real prerequisites are fatal, never a silently skipped green case.
        for signature in [
            "public.configure_compensation_policy(numeric,numeric,integer)",
            "public.create_capacity_job(jsonb,integer,uuid,uuid,numeric)",
            "public.propose_job_substitution(uuid,uuid,text,uuid)",
            "public.respond_job_substitution(uuid,text,text,uuid,boolean)",
            "public.claim_replacement(uuid,integer,integer,uuid)",
        ] {
            assert_eq!(
                db.sql(&format!("select to_regprocedure({}) is not null", q(signature)))
                    .await?,
                "t",
                "Missing actual combined source: {signature}",
            );
        }
        assert_eq!(
            db.sql(
                "select exists(select 1 from pg_trigger where tgrelid='private.job_substitutions'::regclass and tgname='reconcile_directed_marketplace_offer' and not tgisinternal and tgenabled<>'D')",
            )
            .await?,
            "t",
            "The actual PR24 forward migration must run after accepted directed source; no synthetic trigger installation is permitted.",
        );

        let admin = random_uuid();
        let original = random_uuid();
        let market_lecturer = random_uuid();
        let directed_lecturer = random_uuid();
        let organisation = random_uuid();

        let users_values = [&admin, &original, &market_lecturer, &directed_lecturer]
            .iter()
            .map(|id| {
                format!(
                    "({},{})",
                    q(id),
                    q(&format!("fictional-handover-{id}@example.invalid"))
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values{users_values};
    insert into public.user_roles(user_id,role) values({},'admin'),({},'lecturer'),({},'lecturer'),({},'senior_lecturer');
    insert into public.organisations(id,name) values({},'Fictional cross-RPC academy');",
            q(&admin),
            q(&original),
            q(&market_lecturer),
            q(&directed_lecturer),
            q(&organisation),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&original, &market_lecturer, &directed_lecturer], true)
            .await?;

        rpc(
            &db,
            &admin,
            "set_company_premium",
            &[q(&organisation), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
            "aal1",
            None,
        )
        .await?;
        rpc(
            &db,
            &admin,
            "configure_compensation_policy",
            &["29.17".to_owned(), "76.43".to_owned(), "0".to_owned()],
            "aal1",
            None,
        )
        .await?;
        // Current quotes use private per-lecturer settings, so make the two
        // competing recipients deliberately distinct in the actual fixture.
        rpc(
            &db,
            &admin,
            "save_lecturer_compensation",
            &[
                q(&market_lecturer),
                q("daily"),
                "50".to_owned(),
                "400".to_owned(),
                q("AUD"),
                "1".to_owned(),
            ],
            "aal1",
            None,
        )
        .await?;
        rpc(
            &db,
            &admin,
            "save_lecturer_compensation",
            &[
                q(&directed_lecturer),
                q("daily"),
                "50".to_owned(),
                "500".to_owned(),
                q("AUD"),
                "1".to_owned(),
            ],
            "aal1",
            None,
        )
        .await?;

        let base_2072_ms: i64 = (jiff::Timestamp::from_str("2072-01-01T00:00:00Z")
            .map_err(|e| QaError::new(format!("timestamp: {e}")))?
            .as_nanosecond()
            / 1_000_000) as i64;
        let mut sequence: i64 = 0;

        for winner in ["market", "directed"] {
            sequence += 1;
            let start = base_2072_ms + sequence * 7 * 86_400_000;
            let sessions_payload: Vec<Value> = [0_i64, 1_i64]
                .into_iter()
                .map(|day| {
                    let starts_at = format_utc_millis(start + day * 86_400_000)?;
                    let ends_at = format_utc_millis(start + day * 86_400_000 + 3_600_000)?;
                    Ok(json!({ "starts_at": starts_at, "ends_at": ends_at }))
                })
                .collect::<Result<Vec<_>, QaError>>()?;

            let payload = json!({
                "title": "Fictional cross-RPC complete block",
                "delivery_type": "online",
                "location": "https://meeting.example.invalid/cross-rpc",
                "time_zone": "Europe/Berlin",
                "status": "published",
                "gross_amount": 1234.57,
                "gross_total_amount": 2469.13,
                "currency": "AUD",
                "rate_unit": "per_day",
                "terms": "Fictional immutable original terms",
                "requires_contract": false,
                "topic_ids": [],
                "sessions": sessions_payload,
            });
            let job_val = rpc(
                &db,
                &admin,
                "create_capacity_job",
                &[
                    format!("{}::jsonb", q(&payload.to_string())),
                    "1".to_owned(),
                    q(&random_uuid()),
                    q(&organisation),
                    "null".to_owned(),
                ],
                "aal1",
                None,
            )
            .await?;
            let job = job_val
                .as_str()
                .ok_or_else(|| QaError::new("create_capacity_job: expected UUID string"))?
                .to_owned();

            let offers = rpc(&db, &original, "job_offers", &[], "aal1", None).await?;
            let original_quote = offers
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["id"].as_str() == Some(&job)))
                .cloned()
                .ok_or_else(|| {
                    QaError::new("Original actor must receive its own role-priced quote")
                })?;

            let accepted = rpc(
                &db,
                &original,
                "claim_job",
                &[
                    q(&job),
                    q(&random_uuid()),
                    json_scalar_string(&original_quote["terms_version"])?,
                ],
                "aal1",
                None,
            )
            .await?;
            assert_eq!(accepted["status"], "confirmed");
            let claim = accepted["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("claim_job: expected claim_id"))?
                .to_owned();

            let participant_room_val = rpc(
                &db,
                &admin,
                "create_chat_group",
                &[
                    q("Fictional participant room"),
                    format!("array[{}]::uuid[]", q(&original)),
                    q("participant_course"),
                    q(&job),
                ],
                "aal1",
                None,
            )
            .await?;
            let participant_room = participant_room_val
                .as_str()
                .ok_or_else(|| QaError::new("create_chat_group: expected room UUID"))?;

            let rooms_val = db
                .sql_json(&format!(
                    "select jsonb_agg(jsonb_build_object('id',id,'kind',kind) order by kind) from public.chat_rooms where (job_id={} and kind='lecturer_course') or id={}",
                    q(&job),
                    q(participant_room),
                ))
                .await?;
            let rooms = rooms_val
                .as_array()
                .ok_or_else(|| QaError::new("rooms: expected JSON array"))?
                .clone();
            let room_kinds: Vec<&str> = rooms
                .iter()
                .filter_map(|r| r["kind"].as_str())
                .collect();
            assert_eq!(room_kinds, vec!["lecturer_course", "participant_course"]);

            let market_offer = rpc(
                &db,
                &original,
                "request_replacement",
                &[
                    q(&claim),
                    q("Fictional marketplace replacement request"),
                    q("open"),
                    "'{}'::uuid[]".to_owned(),
                    "false".to_owned(),
                    q(&random_uuid()),
                ],
                "aal1",
                None,
            )
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("request_replacement: expected UUID"))?
            .to_owned();

            let directed_offer = rpc(
                &db,
                &original,
                "propose_job_substitution",
                &[
                    q(&claim),
                    q(&directed_lecturer),
                    q("Fictional directed replacement request"),
                    q(&random_uuid()),
                ],
                "aal1",
                None,
            )
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("propose_job_substitution: expected UUID"))?
            .to_owned();

            let market = rpc(
                &db,
                &market_lecturer,
                "replacement_marketplace",
                &[],
                "aal1",
                None,
            )
            .await?
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"].as_str() == Some(&market_offer)))
            .cloned()
            .ok_or_else(|| QaError::new("market replacement offer missing"))?;

            let directed = rpc(
                &db,
                &directed_lecturer,
                "job_substitutions",
                &[],
                "aal1",
                None,
            )
            .await?
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"].as_str() == Some(&directed_offer)))
            .cloned()
            .ok_or_else(|| QaError::new("directed substitution offer missing"))?;

            assert!(
                market["can_claim"].as_bool() == Some(true) && market["quote"].is_object(),
                "market offer must be claimable with quote"
            );
            assert!(
                directed["can_accept"].as_bool() == Some(true)
                    && directed["quote_hash"].as_str().is_some_and(|s| !s.is_empty())
                    && directed["quote"].is_object(),
                "directed offer must be acceptable with quote_hash and quote"
            );
            // Deliberately different individual rates prove preserving history does
            // not force the old lecturer's net onto a different recipient quote.
            let market_total = market["quote"]["total_amount"]
                .as_f64()
                .ok_or_else(|| QaError::new("market quote total_amount"))?;
            let directed_total = directed["quote"]["total_amount"]
                .as_f64()
                .ok_or_else(|| QaError::new("directed quote total_amount"))?;
            assert_ne!(market_total, directed_total);

            let original_accepted = db
                .sql_json(&format!(
                    "select to_jsonb(c) from public.job_claims c where id={}",
                    q(&claim),
                ))
                .await?;
            let original_ledger = db
                .sql(&format!(
                    "select to_jsonb(l) from private.claim_revenue_ledger l where claim_id={}",
                    q(&claim),
                ))
                .await?;
            let sessions = db
                .sql(&format!(
                    "select jsonb_agg(jsonb_build_array(starts_at,ends_at) order by starts_at,ends_at) from public.assignment_sessions where claim_id={}",
                    q(&claim),
                ))
                .await?;

            let market_key = random_uuid();
            let directed_key = random_uuid();
            let f = Arc::new(RaceFixture {
                job,
                claim,
                rooms,
                market_offer,
                directed_offer,
                market,
                directed,
                original_accepted,
                original_ledger,
                sessions,
                market_lecturer: market_lecturer.clone(),
                directed_lecturer: directed_lecturer.clone(),
                market_key: market_key.clone(),
                directed_key: directed_key.clone(),
            });

            let prefix = format!("cross_{}", random_uuid().replace('-', ""));
            let barrier_name = format!("{prefix}_barrier");
            let market_name = format!("{prefix}_market");
            let directed_name = format!("{prefix}_directed");
            let loser = if winner == "market" { "directed" } else { "market" };
            let winner_app = if winner == "market" {
                &market_name
            } else {
                &directed_name
            };
            let loser_app = if loser == "market" {
                &market_name
            } else {
                &directed_name
            };

            let mut barrier = JobBarrier::open(&db, &f.job, &barrier_name).await?;
            let mut handles: Vec<JoinHandle<Result<Value, QaError>>> = Vec::new();

            let race_res: Result<Value, QaError> = async {
                let db_first = db.clone();
                let f_first = f.clone();
                let app_first = winner_app.clone();
                handles.push(tokio::spawn(async move {
                    f_first.call_candidate(&db_first, winner, Some(&app_first)).await
                }));

                observe(
                    &db,
                    &format!(
                        "select exists(select 1 from pg_stat_activity w join pg_stat_activity b on b.pid=any(pg_blocking_pids(w.pid)) where w.datname=current_database() and w.application_name={} and b.application_name={} and w.wait_event_type='Lock')",
                        q(winner_app),
                        q(&barrier_name),
                    ),
                    &format!(
                        "{winner} RPC must hold its real lecturer locks and wait on the named job barrier"
                    ),
                )
                .await?;

                let db_second = db.clone();
                let f_second = f.clone();
                let app_second = loser_app.clone();
                handles.push(tokio::spawn(async move {
                    f_second.call_candidate(&db_second, loser, Some(&app_second)).await
                }));

                observe(
                    &db,
                    &format!(
                        "select exists(select 1 from pg_stat_activity l join pg_stat_activity w on w.pid=any(pg_blocking_pids(l.pid)) where l.datname=current_database() and l.application_name={} and w.application_name={} and l.wait_event_type='Lock' and l.wait_event='advisory')",
                        q(loser_app),
                        q(winner_app),
                    ),
                    &format!(
                        "{loser} RPC must wait on the exact winning RPC PID's lecturer advisory lock"
                    ),
                )
                .await?;

                barrier.release().await?;
                let mut iter = handles.drain(..);
                let h1 = iter.next().expect("winner handle");
                let h2 = iter.next().expect("loser handle");
                let (r1, r2) = tokio::join!(h1, h2);
                let won = r1.map_err(|e| QaError::new(format!("winner task join: {e}")))??;
                let lost = r2.map_err(|e| QaError::new(format!("loser task join: {e}")))??;
                assert_eq!(won["status"], "confirmed");
                assert_eq!(lost["status"], "unavailable");
                Ok(won)
            }
            .await;

            // Always release barrier and terminate any still-running named sessions
            // so fixture drop never hangs even on assertion failure.
            let _ = barrier.release().await;
            let _ = db
                .sql(&format!(
                    "select pg_terminate_backend(pid) from pg_stat_activity where datname=current_database() and application_name in({},{}) and pid<>pg_backend_pid()",
                    q(&market_name),
                    q(&directed_name),
                ))
                .await;
            for h in handles {
                let _ = h.await;
            }
            let result = race_res?;

            let result_claim_id = result["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("winning result missing claim_id"))?;
            let recipient = if winner == "market" {
                &market_lecturer
            } else {
                &directed_lecturer
            };
            let losing_lecturer = if loser == "market" {
                &market_lecturer
            } else {
                &directed_lecturer
            };
            let quote = if winner == "market" {
                &f.market["quote"]
            } else {
                &f.directed["quote"]
            };

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_claims where job_id={} and status='confirmed'",
                    q(&f.job),
                ))
                .await?,
                "1",
            );
            assert_eq!(
                db.sql(&format!(
                    "select lecturer_id from public.job_claims where id={} and job_id={} and status='confirmed'",
                    q(result_claim_id),
                    q(&f.job),
                ))
                .await?,
                *recipient,
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(&f.claim),
                ))
                .await?,
                "0",
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(result_claim_id),
                ))
                .await?,
                "2",
            );
            assert_eq!(
                db.sql(&format!(
                    "select jsonb_agg(jsonb_build_array(starts_at,ends_at) order by starts_at,ends_at) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(result_claim_id),
                ))
                .await?,
                f.sessions,
            );
            let mut expected_cancelled = f.original_accepted.clone();
            expected_cancelled["status"] = json!("cancelled");
            assert_eq!(
                db.sql_json(&format!(
                    "select to_jsonb(c) from public.job_claims c where id={}",
                    q(&f.claim),
                ))
                .await?,
                expected_cancelled,
            );
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(l) from private.claim_revenue_ledger l where claim_id={}",
                    q(&f.claim),
                ))
                .await?,
                f.original_ledger,
            );
            let quote_amount = json_scalar_string(&quote["amount"])?;
            let quote_total_amount = json_scalar_string(&quote["total_amount"])?;
            let quote_currency = json_scalar_string(&quote["currency"])?;
            let quote_terms = json_scalar_string(&quote["terms"])?;
            assert_eq!(
                db.sql(&format!(
                    "select exists(select 1 from public.job_claims c join private.claim_revenue_ledger n on n.claim_id=c.id join private.claim_revenue_ledger old on old.claim_id={} where c.id={} and c.amount={}::numeric and c.total_amount={}::numeric and c.currency={} and c.terms={} and row(n.organisation_id,n.gross_amount,n.gross_total_amount,n.currency) is not distinct from row(old.organisation_id,old.gross_amount,old.gross_total_amount,old.currency) and n.lecturer_net_amount=c.amount and n.lecturer_net_total_amount=c.total_amount and n.platform_total_amount=n.gross_total_amount-n.lecturer_net_total_amount)",
                    q(&f.claim),
                    q(result_claim_id),
                    q(&quote_amount),
                    q(&quote_total_amount),
                    q(&quote_currency),
                    q(&quote_terms),
                ))
                .await?,
                "t",
                "Actual recipient quote/revenue must match without rewriting the original customer snapshot",
            );

            for room in &f.rooms {
                let room_id = room["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("room missing id"))?;
                let room_kind = room["kind"]
                    .as_str()
                    .ok_or_else(|| QaError::new("room missing kind"))?;
                assert_eq!(
                    db.sql(&format!(
                        "select exists(select 1 from public.chat_members where room_id={} and user_id={} and removed_at is null)",
                        q(room_id),
                        q(recipient),
                    ))
                    .await?,
                    "t",
                    "{room_kind}: successor receives membership",
                );
                assert_eq!(
                    db.sql(&format!(
                        "select exists(select 1 from public.chat_members where room_id={} and user_id={} and removed_at is null)",
                        q(room_id),
                        q(&original),
                    ))
                    .await?,
                    if room_kind == "participant_course" {
                        "t"
                    } else {
                        "f"
                    },
                    "{room_kind}: explicit participant-room membership is retained",
                );
                assert_eq!(
                    db.sql(&format!(
                        "select exists(select 1 from public.chat_members where room_id={} and user_id={} and removed_at is null)",
                        q(room_id),
                        q(losing_lecturer),
                    ))
                    .await?,
                    "f",
                    "{room_kind}: losing candidate gets no membership",
                );
            }

            // Check the public permission-filtered room projection as well as owner
            // inspection of membership rows; table state alone cannot prove access.
            let visible_rooms = |who: &str| {
                let db = db.clone();
                let who = who.to_owned();
                async move {
                    let val = db
                        .actor_json(
                            &who,
                            "select coalesce(jsonb_agg(r.id),'[]'::jsonb) from public.chat_rooms_list() r",
                        )
                        .await?;
                    Ok::<Vec<String>, QaError>(
                        val.as_array()
                            .ok_or_else(|| QaError::new("visible_rooms: expected array"))?
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect(),
                    )
                }
            };
            let successor_rooms = visible_rooms(recipient).await?;
            let original_rooms = visible_rooms(&original).await?;
            let losing_rooms = visible_rooms(losing_lecturer).await?;
            for room in &f.rooms {
                let room_id = room["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("room missing id"))?
                    .to_owned();
                let room_kind = room["kind"]
                    .as_str()
                    .ok_or_else(|| QaError::new("room missing kind"))?;
                assert!(
                    successor_rooms.contains(&room_id),
                    "{room_kind}: public projection grants the successor",
                );
                assert!(
                    !original_rooms.contains(&room_id),
                    "{room_kind}: a retained manual membership does not restore lost course authority",
                );
                assert!(
                    !losing_rooms.contains(&room_id),
                    "{room_kind}: public projection excludes the loser",
                );
            }

            assert_eq!(
                db.sql(&format!(
                    "select status from private.replacement_offers where id={}",
                    q(&f.market_offer),
                ))
                .await?,
                if winner == "market" {
                    "completed"
                } else {
                    "cancelled"
                },
            );
            assert_eq!(
                db.sql(&format!(
                    "select status from private.job_substitutions where id={}",
                    q(&f.directed_offer),
                ))
                .await?,
                if winner == "directed" {
                    "accepted"
                } else {
                    "superseded"
                },
            );
            assert_eq!(
                db.sql(&format!(
                    "select (select count(*) from private.replacement_offers where original_claim_id={} and status='open')+(select count(*) from private.job_substitutions where original_claim_id={} and status in('pending','accepting'))",
                    q(&f.claim),
                    q(&f.claim),
                ))
                .await?,
                "0",
            );

            let live_receipt = f.call_candidate(&db, winner, None).await?;
            assert_eq!(live_receipt["status"], "confirmed");
            assert_eq!(live_receipt["claim_id"], result["claim_id"]);
            let loser_receipt = f.call_candidate(&db, loser, None).await?;
            assert_eq!(loser_receipt["status"], "unavailable");

            let history = db
                .sql(&format!(
                    "select jsonb_build_object('market',(select to_jsonb(o) from private.replacement_offers o where id={}),'directed',(select to_jsonb(s) from private.job_substitutions s where id={}),'receipts',(select coalesce(jsonb_agg(to_jsonb(r) order by actor_id,request_id),'[]'::jsonb) from private.replacement_requests r where request_id in({},{})))",
                    q(&f.market_offer),
                    q(&f.directed_offer),
                    q(&market_key),
                    q(&directed_key),
                ))
                .await?;

            rpc(
                &db,
                recipient,
                "cancel_job_assignment",
                &[
                    q(result_claim_id),
                    q("Fictional explicit later cancellation"),
                    q(&random_uuid()),
                ],
                "aal1",
                None,
            )
            .await?;

            let participant = f
                .rooms
                .iter()
                .find(|room| room["kind"].as_str() == Some("participant_course"))
                .ok_or_else(|| QaError::new("participant_course room missing"))?;
            let participant_id = participant["id"]
                .as_str()
                .ok_or_else(|| QaError::new("participant room missing id"))?;

            assert_eq!(
                db.sql(&format!(
                    "select exists(select 1 from public.chat_members where room_id={} and user_id={} and removed_at is null)",
                    q(participant_id),
                    q(recipient),
                ))
                .await?,
                "f",
                "Cancellation removes the successor's assignment-only participant access",
            );
            assert_eq!(
                db.sql(&format!(
                    "select exists(select 1 from public.chat_members where room_id={} and user_id={} and removed_at is null)",
                    q(participant_id),
                    q(&original),
                ))
                .await?,
                "t",
                "Original explicitly invited member remains",
            );

            let replay = f.call_candidate(&db, winner, None).await?;
            assert_eq!(
                replay["status"], "cancelled",
                "Historical handover receipt must report its current cancelled allocation",
            );
            assert_eq!(replay["claim_id"], result["claim_id"]);
            let loser_replay = f.call_candidate(&db, loser, None).await?;
            assert_eq!(loser_replay["status"], "unavailable");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_claims where job_id={} and status='confirmed'",
                    q(&f.job),
                ))
                .await?,
                "0",
            );
            assert_eq!(
                db.sql(&format!(
                    "select jsonb_build_object('market',(select to_jsonb(o) from private.replacement_offers o where id={}),'directed',(select to_jsonb(s) from private.job_substitutions s where id={}),'receipts',(select coalesce(jsonb_agg(to_jsonb(r) order by actor_id,request_id),'[]'::jsonb) from private.replacement_requests r where request_id in({},{})))",
                    q(&f.market_offer),
                    q(&f.directed_offer),
                    q(&market_key),
                    q(&directed_key),
                ))
                .await?,
                history,
                "Retry responses must not rewrite terminal offer/receipt history or resurrect confirmation",
            );
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(l) from private.claim_revenue_ledger l where claim_id={}",
                    q(&f.claim),
                ))
                .await?,
                f.original_ledger,
            );

            println!(
                "PASS real cross-RPC {winner}-first observed-lock race: unique successor, immutable pricing, both chats, terminal offers, current historical receipt"
            );
        }

        Ok(())
    })
    .await
    .expect("db_replacement_directed_handover failed");
}
