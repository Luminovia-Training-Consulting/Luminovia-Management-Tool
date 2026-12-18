//! Ported from `scripts/accounting-observed-lock-db-tests.mjs`.
//! Verifies observed PostgreSQL row-lock ordering, authority re-evaluation under
//! concurrent profile/membership changes, and exact decimal export snapshots.

use std::future::Future;
use std::process::Stdio;
use std::str::FromStr;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sqlx::{Connection, Executor, PgConnection, postgres::PgConnectOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{collect_utf8, random_uuid};

enum HeldBackend {
    Docker {
        child: Box<Child>,
        stdin: Option<ChildStdin>,
        stderr_task: JoinHandle<Result<String, QaError>>,
    },
    Sqlx {
        release_tx: oneshot::Sender<bool>,
        done_rx: oneshot::Receiver<Result<(), QaError>>,
    },
}

struct HeldTx {
    tag: String,
    backend: Option<HeldBackend>,
}

impl HeldTx {
    async fn start(db: &TestDatabase, who: &str, text: &str) -> Result<Self, QaError> {
        let tag = format!("accounting_review_{}", random_uuid());
        let marker = format!("held_{}", random_uuid());
        let claims = json!({
            "sub": who,
            "aal": "aal2",
            "role": "authenticated",
        })
        .to_string();

        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            let setup_sql = format!(
                "begin;set local application_name={};set local statement_timeout='7s';set local idle_in_transaction_session_timeout='10s';set local role authenticated;set local request.jwt.claims={};{};",
                q(&tag),
                q(&claims),
                text,
            );
            timeout(
                Duration::from_millis(7000),
                conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(setup_sql))),
            )
            .await
            .map_err(|_| QaError::new("Hold timeout"))??;
            let (release_tx, release_rx) = oneshot::channel::<bool>();
            let (done_tx, done_rx) = oneshot::channel::<Result<(), QaError>>();
            tokio::spawn(async move {
                let commit = release_rx.await.unwrap_or(false);
                let stmt = if commit { "commit;" } else { "rollback;" };
                let res = conn.execute(stmt).await.map(|_| ()).map_err(QaError::from);
                let _ = conn.close().await;
                let _ = done_tx.send(res);
            });
            return Ok(Self {
                tag,
                backend: Some(HeldBackend::Sqlx {
                    release_tx,
                    done_rx,
                }),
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
            .ok_or_else(|| QaError::new("Failed to open held psql stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| QaError::new("Failed to open held psql stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| QaError::new("Failed to open held psql stderr"))?;

        let stderr_task = tokio::spawn(collect_utf8(stderr));
        let mut lines = BufReader::new(stdout).lines();

        let payload = format!(
            "begin;set local application_name={};set local statement_timeout='7s';set local idle_in_transaction_session_timeout='10s';set local role authenticated;set local request.jwt.claims={};{text};\n\\echo {marker}\n",
            q(&tag),
            q(&claims),
        );
        stdin.write_all(payload.as_bytes()).await?;
        stdin.flush().await?;

        let wait_marker = async {
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) if line.contains(&marker) => return Ok(()),
                    Ok(Some(_)) => {}
                    Ok(None) => return Err(QaError::new("psql closed before hold marker")),
                    Err(e) => return Err(QaError::from(e)),
                }
            }
        };

        let mut held = Self {
            tag,
            backend: Some(HeldBackend::Docker {
                child: Box::new(child),
                stdin: Some(stdin),
                stderr_task,
            }),
        };

        if let Err(err) = timeout(Duration::from_millis(7000), wait_marker)
            .await
            .map_err(|_| QaError::new("Hold timeout"))
            .and_then(|r| r)
        {
            let _ = held.finish(false).await;
            return Err(err);
        }
        Ok(held)
    }

    async fn finish(&mut self, commit: bool) -> Result<(), QaError> {
        let Some(backend) = self.backend.take() else {
            return Ok(());
        };
        match backend {
            HeldBackend::Sqlx {
                release_tx,
                done_rx,
            } => {
                let _ = release_tx.send(commit);
                done_rx
                    .await
                    .map_err(|_| QaError::new("Held sqlx task cancelled"))?
            }
            HeldBackend::Docker {
                mut child,
                mut stdin,
                stderr_task,
            } => {
                if let Some(mut s) = stdin.take() {
                    let end_cmd = if commit {
                        "commit;\n\\q\n"
                    } else {
                        "rollback;\n\\q\n"
                    };
                    let _ = s.write_all(end_cmd.as_bytes()).await;
                    let _ = s.shutdown().await;
                }
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                assert_eq!(status.code(), Some(0), "held psql failed: {err_text}");
                Ok(())
            }
        }
    }
}

async fn blocked(db: &TestDatabase, tag: &str, holder: &str) -> Result<(), QaError> {
    let deadline = Instant::now() + Duration::from_millis(5000);
    let database = db.database();
    while Instant::now() < deadline {
        let observed = db
            .sql(&format!(
                "with recursive blockers(pid)as(select unnest(pg_blocking_pids(w.pid))from pg_stat_activity w where w.datname={}and w.application_name={}and w.wait_event_type='Lock'and w.wait_event in('transactionid','tuple')union select unnest(pg_blocking_pids(b.pid))from blockers b)select exists(select 1 from blockers b join pg_stat_activity h on h.pid=b.pid where h.application_name={})",
                q(database),
                q(tag),
                q(holder),
            ))
            .await?;
        if observed == "t" {
            return Ok(());
        }
        sleep(Duration::from_millis(20)).await;
    }
    Err(QaError::new(
        "Actual source/profile row lock overlap was not observed",
    ))
}

fn export_sql(source: &str, id: &str, key: &str) -> String {
    format!(
        "select public.create_accounting_export({},array[{}]::uuid[],{})",
        q(source),
        q(id),
        q(key),
    )
}

async fn race<F, Fut>(
    db: &TestDatabase,
    who: &str,
    source: &str,
    id: &str,
    hold: &mut HeldTx,
    while_held: F,
) -> Result<Result<String, QaError>, QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    let tag = format!("accounting_export_{}", random_uuid());
    let db_clone = std::sync::Arc::new(());
    let _ = db_clone;
    let export_stmt = format!(
        "set local application_name={};set local statement_timeout='7s';{}",
        q(&tag),
        export_sql(source, id, &random_uuid()),
    );
    let claims = json!({
        "sub": who,
        "aal": "aal1",
        "role": "authenticated",
    })
    .to_string();
    let full_stmt = format!(
        "begin;set local role authenticated;set local request.jwt.claims={};{export_stmt};commit;",
        q(&claims),
    );
    // Run the queued export concurrently via sqlx/docker-psql using db's own connection info.
    let pending = spawn_actor_query(db, who, "aal1", export_stmt);
    let _ = full_stmt;

    let res = async {
        blocked(db, &tag, &hold.tag).await?;
        while_held().await?;
        hold.finish(true).await?;
        let out = pending
            .await
            .map_err(|e| QaError::new(format!("race join error: {e}")))?;
        Ok::<Result<String, QaError>, QaError>(out)
    }
    .await;

    if res.is_err() {
        let _ = hold.finish(false).await;
    }
    res
}

fn spawn_actor_query(
    db: &TestDatabase,
    who: &str,
    aal: &str,
    text: String,
) -> JoinHandle<Result<String, QaError>> {
    let container = db.container().to_owned();
    let database = db.database().to_owned();
    let who = who.to_owned();
    let aal = aal.to_owned();
    let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
        .ok()
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .filter(|s| !s.trim().is_empty());
    let claims = json!({
        "sub": who,
        "aal": aal,
        "role": "authenticated",
    })
    .to_string();
    let stmt = format!(
        "begin;set local role authenticated;set local request.jwt.claims={};{};commit;",
        q(&claims),
        text,
    );

    tokio::spawn(async move {
        if let Some(url) = env_url {
            crate::qa::db::execute_url_sql(&url, &database, &stmt).await
        } else {
            crate::qa::db::container_sql(&container, &database, &stmt, true).await
        }
    })
}

async fn seed_pdf(db: &TestDatabase, owner: &str, kind: &str) -> Result<(String, String), QaError> {
    let id = random_uuid();
    let version = random_uuid();
    let key = random_uuid();
    let obj = format!("{owner}/{version}");
    db.sql(&format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values({},{},{},'personal',{},'Fictional reviewed.pdf','application/pdf',100,'clean',{});
         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)values({},{},{},{},1,{},'Fictional reviewed.pdf','application/pdf',100,'clean',repeat('e',64));
         update public.documents set current_version_id={}where id={};",
        q(&id),
        q(owner),
        q(owner),
        q(kind),
        q(&key),
        q(&version),
        q(&id),
        q(owner),
        q(&key),
        q(&obj),
        q(&version),
        q(&id),
    ))
    .await?;
    Ok((id, version))
}

#[tokio::test]
async fn db_accounting_observed_lock() {
    if !qa::require_portal_test_mode("db_accounting_observed_lock") {
        return;
    }

    with_default_test_database("accounting_observed", |db| async move {
        for signature in [
            "public.register_customer_invoice(jsonb,uuid)",
            "public.record_customer_invoice_payment(uuid,text,timestamptz,text,uuid)",
            "public.create_accounting_export(text,uuid[],uuid)",
            "public.record_invoice_payment(uuid,numeric,timestamptz,text,uuid)",
            "public.void_invoice_payment(uuid,text)",
            "public.manage_client_organisation(uuid,uuid,boolean)",
            "public.set_account_roles(uuid,text[])",
        ] {
            assert_eq!(
                db.sql(&format!("select to_regprocedure({}) is not null", q(signature)))
                    .await?,
                "t",
                "Actual accounting/public authority prerequisite missing: {signature}"
            );
        }

        let peer_admin = random_uuid();
        let admin = random_uuid();
        let teacher = random_uuid();
        let client = random_uuid();
        let manager = random_uuid();
        let org = random_uuid();

        let users_sql = [&peer_admin, &admin, &teacher, &client, &manager]
            .into_iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email)values{users_sql};
             insert into public.user_roles(user_id,role)values({},'admin'),({},'admin'),({},'lecturer'),({},'client'),({},'management');
             insert into public.organisations(id,name)values({},'Fictional review customer');
             insert into public.client_organisation_memberships(user_id,organisation_id)values({},{});",
            q(&peer_admin),
            q(&admin),
            q(&teacher),
            q(&client),
            q(&manager),
            q(&org),
            q(&client),
            q(&org),
        ))
        .await?;

        let claim = random_uuid();
        let job = random_uuid();
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)values({},'Fictional reviewed assignment','Fictional review customer','online','filled',100.01,100.01,'AUD','fixed_total','Fictional accepted source');
             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)values({},{},{},{},100.01,100.01,'AUD','fixed_total','Fictional accepted source',1);
             insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)values({},{},{},{},200.03,200.03,50,100.02,100.01,100.01,'AUD');",
            q(&job),
            q(&claim),
            q(&job),
            q(&teacher),
            q(&random_uuid()),
            q(&claim),
            q(&job),
            q(&org),
            q(&teacher),
        ))
        .await?;

        let (customer_pdf_id, customer_pdf_version) = seed_pdf(&db, &admin, "material").await?;
        let (_lecturer_pdf_id, lecturer_pdf_version) = seed_pdf(&db, &teacher, "invoice").await?;

        let registration_key = random_uuid();
        let registration_payload = json!({
            "claim_ids": [claim],
            "number": "FICTIONAL-REVIEW-001",
            "issued_on": "2001-01-01",
            "due_on": "2001-02-01",
            "currency": "AUD",
            "total_amount": "200.03",
            "document_version_id": customer_pdf_version,
            "difference_reason": "",
        });
        let reg_raw = db
            .actor_with_aal(
                &admin,
                "aal2",
                &format!(
                    "select public.register_customer_invoice({}::jsonb,{})",
                    q(&registration_payload.to_string()),
                    q(&registration_key),
                ),
            )
            .await?;
        let reg_val: Value = serde_json::from_str(&reg_raw)?;
        let customer = reg_val["id"]
            .as_str()
            .ok_or_else(|| QaError::new("customer invoice id missing"))?
            .to_owned();

        let lecturer = random_uuid();
        db.sql(&format!(
            "insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,status)values({},{},'FICTIONAL-REVIEW-LECTURER','2001-01-01','2001-02-01','AUD',100.01,{},{},'approved');
             insert into public.invoice_items(invoice_id,claim_id)values({},{});",
            q(&lecturer),
            q(&teacher),
            q(&lecturer_pdf_version),
            q(&random_uuid()),
            q(&lecturer),
            q(&claim),
        ))
        .await?;

        let evidence = db
            .sql(&format!(
                "select jsonb_build_object('claim',(select to_jsonb(c)from public.job_claims c where id={}),'ledger',(select to_jsonb(l)from private.claim_revenue_ledger l where claim_id={}),'pdf',(select to_jsonb(v)from public.document_versions v where id={}))::text",
                q(&claim),
                q(&claim),
                q(&customer_pdf_version),
            ))
            .await?;

        let payment_key = random_uuid();
        let mut hold = HeldTx::start(
            &db,
            &admin,
            &format!(
                "select public.record_customer_invoice_payment({},'33.34','2001-01-02T12:00Z','Fictional observed payment',{})",
                q(&customer),
                q(&payment_key),
            ),
        )
        .await?;
        let denied = race(&db, &client, "customer", &customer, &mut hold, || {
            let db = db.clone();
            let admin = admin.clone();
            let client = client.clone();
            let org = org.clone();
            async move {
                db.actor_with_aal(
                    &admin,
                    "aal2",
                    &format!(
                        "select public.manage_client_organisation({},{},true)",
                        q(&client),
                        q(&org),
                    ),
                )
                .await?;
                Ok(())
            }
        })
        .await?;
        let denied_err = denied.expect_err("expected 42501");
        assert!(denied_err.matches("42501"), "{denied_err}");
        assert_eq!(
            db.sql(&format!(
                "select count(*)from private.accounting_exports where actor_id={}",
                q(&client),
            ))
            .await?,
            "0"
        );
        println!(
            "PASS Observed queued export rechecks actual revoked customer membership and mints no snapshot"
        );

        db.actor_with_aal(
            &admin,
            "aal2",
            &format!(
                "select public.manage_client_organisation({},{},false)",
                q(&client),
                q(&org),
            ),
        )
        .await?;
        let prior = db
            .actor_json(&client, &export_sql("customer", &customer, &random_uuid()))
            .await?;
        let prior_id = prior["id"]
            .as_str()
            .ok_or_else(|| QaError::new("prior.id missing"))?
            .to_owned();

        let mut hold = HeldTx::start(
            &db,
            &admin,
            &format!(
                "select public.record_customer_invoice_payment({},'33.34','2001-01-03T12:00Z','Fictional second payment',{})",
                q(&customer),
                q(&random_uuid()),
            ),
        )
        .await?;
        let current_raw =
            race(&db, &client, "customer", &customer, &mut hold, || async { Ok(()) }).await??;
        let current: Value = serde_json::from_str(&current_raw)?;
        assert_eq!(current["invoices"][0]["paid_total"], "66.68");
        assert_eq!(current["invoices"][0]["outstanding_total"], "133.35");
        assert_eq!(
            current["invoices"][0]["payments"]
                .as_array()
                .map_or(0, Vec::len),
            2
        );
        assert_eq!(current["invoices"][0]["accepted_charge_total"], Value::Null);
        assert_eq!(
            db.actor_json(
                &client,
                &format!("select public.accounting_export({})", q(&prior_id)),
            )
            .await?["invoices"][0]["paid_total"],
            "33.34"
        );
        println!(
            "PASS Observed customer payment/export lock gives coherent exact-decimal snapshots while preserving old evidence"
        );

        let mut hold = HeldTx::start(
            &db,
            &admin,
            &format!(
                "select public.record_invoice_payment({},33.34,'2001-01-02T12:00Z','Fictional lecturer payment',{})",
                q(&lecturer),
                q(&random_uuid()),
            ),
        )
        .await?;
        let paid_raw =
            race(&db, &teacher, "own", &lecturer, &mut hold, || async { Ok(()) }).await??;
        let paid: Value = serde_json::from_str(&paid_raw)?;
        let paid_id = paid["id"]
            .as_str()
            .ok_or_else(|| QaError::new("paid.id missing"))?
            .to_owned();
        assert_eq!(paid["invoices"][0]["paid_total"], "33.34");
        assert_eq!(paid["invoices"][0]["outstanding_total"], "66.67");
        let payment = paid["invoices"][0]["payments"][0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("payment id missing"))?
            .to_owned();

        let mut hold = HeldTx::start(
            &db,
            &admin,
            &format!(
                "select public.void_invoice_payment({},'Fictional reviewed correction')",
                q(&payment),
            ),
        )
        .await?;
        let corrected_raw =
            race(&db, &teacher, "own", &lecturer, &mut hold, || async { Ok(()) }).await??;
        let corrected: Value = serde_json::from_str(&corrected_raw)?;
        assert_eq!(corrected["invoices"][0]["paid_total"], "0.00");
        assert_eq!(corrected["invoices"][0]["outstanding_total"], "100.01");
        assert!(!corrected["invoices"][0]["payments"][0]["voided_at"].is_null());
        assert_eq!(
            db.actor_json(
                &teacher,
                &format!("select public.accounting_export({})", q(&paid_id)),
            )
            .await?["invoices"][0]["paid_total"],
            "33.34"
        );
        println!(
            "PASS Observed lecturer payment and reversal/export locks preserve both source states without mixed totals"
        );

        let fresh_claim = random_uuid();
        let fresh_job = random_uuid();
        let (fresh_pdf_id, fresh_pdf_version) = seed_pdf(&db, &admin, "material").await?;
        db.sql(&format!(
            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)values({},'Fictional queued registration','Fictional review customer','online','filled',100.01,100.01,'AUD','fixed_total','Fictional fresh accepted source');
             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)values({},{},{},{},100.01,100.01,'AUD','fixed_total','Fictional fresh accepted source',1);
             insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)values({},{},{},{},200.03,200.03,50,100.02,100.01,100.01,'AUD');",
            q(&fresh_job),
            q(&fresh_claim),
            q(&fresh_job),
            q(&teacher),
            q(&random_uuid()),
            q(&fresh_claim),
            q(&fresh_job),
            q(&org),
            q(&teacher),
        ))
        .await?;

        let mut fresh_payload = registration_payload.clone();
        fresh_payload["claim_ids"] = json!([fresh_claim]);
        fresh_payload["number"] = json!("FICTIONAL-QUEUED-REGISTRATION");
        fresh_payload["document_version_id"] = json!(fresh_pdf_version);

        let gross_key = random_uuid();
        let gross_raw = db
            .actor_with_aal(
                &admin,
                "aal2",
                &export_sql("customer", &customer, &gross_key),
            )
            .await?;
        let gross: Value = serde_json::from_str(&gross_raw)?;
        let gross_id = gross["id"]
            .as_str()
            .ok_or_else(|| QaError::new("gross.id missing"))?
            .to_owned();

        let operation_count = db
            .sql(&format!(
                "select count(*)from private.accounting_operations where actor_id={}",
                q(&admin),
            ))
            .await?;
        let audit_count = db
            .sql(&format!(
                "select count(*)from public.audit_events where actor_id={}and action like 'accounting.%'",
                q(&admin),
            ))
            .await?;

        let mut hold = HeldTx::start(
            &db,
            &peer_admin,
            &format!(
                "reset role;select 1 from public.profiles where id={} for update;delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'guest')",
                q(&admin),
                q(&admin),
                q(&admin),
            ),
        )
        .await?;

        let requests = [
            format!(
                "select public.register_customer_invoice({}::jsonb,{})",
                q(&fresh_payload.to_string()),
                q(&random_uuid()),
            ),
            format!(
                "select public.register_customer_invoice({}::jsonb,{})",
                q(&registration_payload.to_string()),
                q(&registration_key),
            ),
            format!(
                "select public.record_customer_invoice_payment({},'1.00','2001-01-04T12:00Z','Fictional fresh queued payment',{})",
                q(&customer),
                q(&random_uuid()),
            ),
            format!(
                "select public.record_customer_invoice_payment({},'33.34','2001-01-02T12:00Z','Fictional observed payment',{})",
                q(&customer),
                q(&payment_key),
            ),
            export_sql("lecturer_all", &lecturer, &random_uuid()),
            export_sql("customer", &customer, &gross_key),
        ];

        let mut queued: Vec<JoinHandle<Result<String, QaError>>> = Vec::with_capacity(6);
        let queue_res = async {
            for text in &requests {
                let tag = format!("accounting_authority_{}", random_uuid());
                let handle = spawn_actor_query(
                    &db,
                    &admin,
                    "aal2",
                    format!("set local application_name={};set local statement_timeout='7s';{text}", q(&tag)),
                );
                queued.push(handle);
                blocked(&db, &tag, &hold.tag).await?;
            }
            hold.finish(true).await?;
            let mut outcomes = Vec::with_capacity(queued.len());
            for handle in queued.drain(..) {
                let res = handle
                    .await
                    .map_err(|e| QaError::new(format!("queued join error: {e}")))?;
                outcomes.push(res);
            }
            assert_eq!(outcomes.len(), 6);
            for outcome in outcomes {
                let err = outcome.expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            Ok::<(), QaError>(())
        }
        .await;

        let _ = hold.finish(false).await;
        for handle in queued {
            let _ = handle.await;
        }
        queue_res?;

        assert_eq!(
            db.actor_with_aal(
                &admin,
                "aal2",
                "select private.has_permission('finance.gross.read')or private.has_permission('finance.manage')",
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*)from private.accounting_operations where actor_id={}",
                q(&admin),
            ))
            .await?,
            operation_count
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*)from public.audit_events where actor_id={}and action like 'accounting.%'",
                q(&admin),
            ))
            .await?,
            audit_count
        );
        assert_eq!(
            db.sql(&format!(
                "select kind from public.documents where id={}",
                q(&fresh_pdf_id),
            ))
            .await?,
            "material"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*)from private.accounting_customer_items where claim_id={}",
                q(&fresh_claim),
            ))
            .await?,
            "0"
        );
        let err = db
            .actor_with_aal(
                &admin,
                "aal2",
                &format!("select public.accounting_export({})", q(&gross_id)),
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS Committed role loss precedes six queued fresh/retry paths, denies old gross snapshots and writes no accounting receipt"
        );

        assert_eq!(
            db.sql(&format!(
                "select jsonb_build_object('claim',(select to_jsonb(c)from public.job_claims c where id={}),'ledger',(select to_jsonb(l)from private.claim_revenue_ledger l where claim_id={}),'pdf',(select to_jsonb(v)from public.document_versions v where id={}))::text",
                q(&claim),
                q(&claim),
                q(&customer_pdf_version),
            ))
            .await?,
            evidence
        );
        for who in [&teacher, &manager, &admin] {
            assert_eq!(
                db.actor_with_aal(
                    who,
                    "aal2",
                    &format!("select private.can_access_document({})", q(&customer_pdf_id)),
                )
                .await?,
                "f"
            );
            assert_eq!(
                db.actor_with_aal(
                    who,
                    "aal2",
                    &format!(
                        "select count(*)from public.document_versions where id={}",
                        q(&customer_pdf_version),
                    ),
                )
                .await?,
                "0"
            );
        }
        assert_eq!(
            db.actor(
                &client,
                &format!("select private.can_access_document({})", q(&customer_pdf_id)),
            )
            .await?,
            "t"
        );
        println!(
            "PASS Accepted source/PDF stay unchanged; lecturer, net finance and revoked uploader have no customer PDF bypass while assigned customers retain access"
        );
        println!(
            "\n5 accounting observed-lock PostgreSQL groups passed; native Auth/scanning remain separate gates."
        );
        Ok(())
    })
    .await
    .expect("db_accounting_observed_lock failed");
}
