//! Ported from `scripts/accounting-course-db-tests.mjs`.
//! Exercises Accounting and course document registry composition using the real migrated guards.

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
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{collect_utf8, migration_names, random_uuid, read_migration_text};

enum HeldLockBackend {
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

struct HeldDocumentLock {
    holder: String,
    backend: Option<HeldLockBackend>,
}

impl HeldDocumentLock {
    async fn start(db: &TestDatabase, document: &str) -> Result<Self, QaError> {
        let holder = format!("document_gate_{}", random_uuid());
        let marker = format!("held_{}", random_uuid());

        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            let lock_sql = format!(
                "begin;set local application_name={};set local idle_in_transaction_session_timeout='10s';select id from public.documents where id={}for update;",
                q(&holder),
                q(document),
            );
            timeout(
                Duration::from_millis(7000),
                conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(lock_sql))),
            )
            .await
            .map_err(|_| QaError::new("Document hold point timed out"))??;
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
            return Ok(Self {
                holder,
                backend: Some(HeldLockBackend::Sqlx {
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
            "begin;set local application_name={};set local idle_in_transaction_session_timeout='10s';select id from public.documents where id={}for update;\n\\echo {marker}\n",
            q(&holder),
            q(document),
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
            holder,
            backend: Some(HeldLockBackend::Docker {
                child: Box::new(child),
                stdin: Some(stdin),
                stderr_task,
            }),
        };

        if let Err(err) = timeout(Duration::from_millis(7000), wait_marker)
            .await
            .map_err(|_| QaError::new("Document hold point timed out"))
            .and_then(|r| r)
        {
            let _ = held.release().await;
            return Err(err);
        }

        Ok(held)
    }

    async fn release(&mut self) -> Result<(), QaError> {
        let Some(backend) = self.backend.take() else {
            return Ok(());
        };
        match backend {
            HeldLockBackend::Sqlx {
                release_tx,
                done_rx,
            } => {
                let _ = release_tx.send(());
                done_rx
                    .await
                    .map_err(|_| QaError::new("Held sqlx task cancelled"))?
            }
            HeldLockBackend::Docker {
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
                assert_eq!(status.code(), Some(0), "{err_text}");
                Ok(())
            }
        }
    }
}

/// Observe two real SQL operations waiting on one owned document row, including
/// PostgreSQL's intervening tuple-lock queue. Mirrors `documentRegistrationRace`.
async fn document_registration_race<F1, Fut1, F2, Fut2>(
    db: &TestDatabase,
    document: &str,
    op1: F1,
    op2: F2,
) -> Result<(Result<String, QaError>, Result<String, QaError>), QaError>
where
    F1: FnOnce(String) -> Fut1,
    Fut1: Future<Output = Result<String, QaError>> + Send + 'static,
    F2: FnOnce(String) -> Fut2,
    Fut2: Future<Output = Result<String, QaError>> + Send + 'static,
{
    let mut lock = HeldDocumentLock::start(db, document).await?;
    let holder = lock.holder.clone();
    let database = db.database().to_owned();

    let tag1 = format!("document_waiter_{}", random_uuid());
    let tag2 = format!("document_waiter_{}", random_uuid());

    let handle1 = tokio::spawn(op1(tag1.clone()));
    let mut handle2: Option<JoinHandle<Result<String, QaError>>> = None;

    let wait_for_waiter = |tag: String| {
        let holder = holder.clone();
        let database = database.clone();
        async move {
            let deadline = Instant::now() + Duration::from_millis(5000);
            let mut observed = false;
            while Instant::now() < deadline {
                let dependency = db
                    .sql(&format!(
                        "with recursive blockers(pid)as(select unnest(pg_blocking_pids(w.pid))from pg_stat_activity w where w.datname={}and w.application_name={}and w.wait_event_type='Lock'and w.wait_event in('transactionid','tuple')union select unnest(pg_blocking_pids(b.pid))from blockers b)select exists(select 1 from blockers b join pg_stat_activity h on h.pid=b.pid where h.application_name={})",
                        q(&database),
                        q(&tag),
                        q(&holder),
                    ))
                    .await?;
                if dependency == "t" {
                    observed = true;
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
            assert!(
                observed,
                "Actual document row/tuple-queue wait must be observed"
            );
            Ok::<(), QaError>(())
        }
    };

    let observe_res = async {
        wait_for_waiter(tag1).await?;
        let h2 = tokio::spawn(op2(tag2.clone()));
        handle2 = Some(h2);
        wait_for_waiter(tag2).await?;
        Ok::<(), QaError>(())
    }
    .await;

    let release_res = lock.release().await;

    let res1 = handle1
        .await
        .map_err(|e| QaError::new(format!("Race operation 1 panicked: {e}")))?;
    let res2 = match handle2 {
        Some(h2) => Some(
            h2.await
                .map_err(|e| QaError::new(format!("Race operation 2 panicked: {e}")))?,
        ),
        None => None,
    };

    observe_res?;
    release_res?;
    let res2 = res2.ok_or_else(|| QaError::new("Race operation 2 was not started"))?;
    Ok((res1, res2))
}

struct CourseFixture {
    document: String,
    version: String,
    payload: Value,
}

#[tokio::test]
async fn db_accounting_course() {
    if !qa::require_portal_test_mode("db_accounting_course") {
        return;
    }

    let files = migration_names().expect("load migration names");
    let owned: Vec<&str> = files
        .iter()
        .copied()
        .filter(|name| name.ends_with("_accounting_interoperability.sql"))
        .collect();
    assert_eq!(owned.len(), 1);
    let accounting = owned[0];
    let predecessor = *files
        .iter()
        .rfind(|name| **name < accounting)
        .expect("predecessor migration must exist");

    with_test_database(
        "accounting_course_contract",
        TestDatabaseOptions::migrations_through(&predecessor[..14]),
        |db| async move {
            assert_eq!(
                db.sql("select to_regclass('private.course_resources') is not null")
                    .await?,
                "t"
            );
            db.sql(read_migration_text(accounting)?).await?;

            let admin = random_uuid();
            let teacher = random_uuid();
            let org = random_uuid();
            let template = random_uuid();
            let run = random_uuid();

            db.sql(&format!(
                "insert into auth.users(id,email)values({},{}),({},{});insert into public.user_roles(user_id,role)values({},'admin'),({},'lecturer');insert into public.organisations(id,name)values({},'Fictional accounting contract customer');insert into public.course_templates(id,title)values({},'Fictional registry course');insert into public.course_runs(id,template_id,organisation_id)values({},{},{});",
                q(&admin),
                q(&format!("{admin}@example.invalid")),
                q(&teacher),
                q(&format!("{teacher}@example.invalid")),
                q(&admin),
                q(&teacher),
                q(&org),
                q(&template),
                q(&run),
                q(&template),
                q(&org),
            ))
            .await?;

            let mut checks = 0_usize;

            let fixture = || {
                let db = db.clone();
                let admin = admin.clone();
                let teacher = teacher.clone();
                let org = org.clone();
                async move {
                    let document = random_uuid();
                    let version = random_uuid();
                    let claim = random_uuid();
                    let job = random_uuid();
                    let request = random_uuid();
                    db.sql(&format!(
                        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)values({},'Fictional contract invoice assignment','Fictional accounting contract customer','online','filled',100.01,100.01,'AUD','fixed_total','Fictional immutable agreement');insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)values({},{},{},{},100.01,100.01,'AUD','fixed_total','Fictional immutable agreement',1);insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)values({},{},{},{},200.03,200.03,50,100.02,100.01,100.01,'AUD');insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)values({},{},{},'personal','material','Fictional contract evidence.pdf','application/pdf',100,'clean',{});insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)values({},{},{},{},1,{},'Fictional contract evidence.pdf','application/pdf',100,'clean',repeat('b',64));update public.documents set current_version_id={}where id={};",
                        q(&job),
                        q(&claim),
                        q(&job),
                        q(&teacher),
                        q(&random_uuid()),
                        q(&claim),
                        q(&job),
                        q(&org),
                        q(&teacher),
                        q(&document),
                        q(&admin),
                        q(&admin),
                        q(&request),
                        q(&version),
                        q(&document),
                        q(&admin),
                        q(&request),
                        q(&format!("fictional/{version}")),
                        q(&version),
                        q(&document),
                    ))
                    .await?;
                    Ok::<CourseFixture, QaError>(CourseFixture {
                        document,
                        version: version.clone(),
                        payload: json!({
                            "claim_ids": [claim],
                            "number": format!("FICTIONAL-CONTRACT-{request}"),
                            "issued_on": "2001-01-01",
                            "due_on": "2001-02-01",
                            "currency": "AUD",
                            "total_amount": "200.03",
                            "document_version_id": version,
                            "difference_reason": "",
                        }),
                    })
                }
            };

            let register_sql = |f: &CourseFixture| {
                format!(
                    "select public.register_customer_invoice({}::jsonb,{})",
                    q(&f.payload.to_string()),
                    q(&random_uuid()),
                )
            };
            let register = |f: &CourseFixture| {
                let db = db.clone();
                let admin = admin.clone();
                let stmt = register_sql(f);
                async move { db.actor_with_aal(&admin, "aal2", &stmt).await }
            };
            let share_sql = |f: &CourseFixture| {
                format!(
                    "insert into private.course_resources(run_id,version_id,audience,category,created_by)values({},{},'participants','material',{})returning id",
                    q(&run),
                    q(&f.version),
                    q(&admin),
                )
            };
            let refs = |f: &CourseFixture| {
                let db = db.clone();
                let doc = f.document.clone();
                let ver = f.version.clone();
                async move {
                    db.sql(&format!(
                        "select (select count(*)from private.accounting_customer_invoices where document_id={})::text||(select count(*)from private.course_resources where version_id={})::text",
                        q(&doc),
                        q(&ver),
                    ))
                    .await
                }
            };

            let shared = fixture().await?;
            let resource = db.sql(&share_sql(&shared)).await?;
            let err = register(&shared)
                .await
                .expect_err("expected 42501 when sharing already exists");
            assert!(err.matches("42501"), "expected 42501, got {err}");
            assert_eq!(refs(&shared).await?, "01");
            assert_eq!(
                db.sql(&format!(
                    "select kind from public.documents where id={}",
                    q(&shared.document)
                ))
                .await?,
                "material"
            );
            checks += 1;
            println!("PASS Existing course history refuses customer registration without changing its original material");

            db.sql(&format!(
                "update private.course_resources set removed_at=clock_timestamp()where id={}",
                q(&resource)
            ))
            .await?;
            let err = register(&shared)
                .await
                .expect_err("expected 42501 for removed course resource");
            assert!(err.matches("42501"), "expected 42501, got {err}");
            assert_eq!(refs(&shared).await?, "01");
            assert_eq!(
                db.sql(&format!(
                    "select count(*)from private.course_resources where id={}and removed_at is not null",
                    q(&resource)
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Removed historical course references remain incompatible with a dedicated financial PDF");

            {
                let support = fixture().await?;
                let wiki = fixture().await?;
                let ticket = random_uuid();
                let page = random_uuid();
                let wiki_link = random_uuid();
                db.sql(&format!(
                    "begin;
          insert into private.support_tickets(id,requester_id,category,title,description)
            values({},{},'invoice','Fictional support record','Fictional internal evidence');
          insert into private.support_attachments(ticket_id,document_id,version_id,attached_by,internal)
            values({},{},{},{},true);
          insert into public.wiki_pages(id,owner_id,published_version) values({},{},1);
          insert into public.wiki_revisions(page_id,version,title,locale,category_id,content,content_text,editor_id,published)
            values({},1,'Fictional wiki page','en',(select id from public.knowledge_categories where kind='wiki' and slug='general'),'{{}}','',{},true);
          insert into private.wiki_revision_attachments(id,page_id,revision,version_id,added_by)
            values({},{},1,{},{});
          commit;",
                    q(&ticket),
                    q(&admin),
                    q(&ticket),
                    q(&support.document),
                    q(&support.version),
                    q(&admin),
                    q(&page),
                    q(&admin),
                    q(&page),
                    q(&admin),
                    q(&wiki_link),
                    q(&page),
                    q(&wiki.version),
                    q(&admin),
                ))
                .await?;
                let err = register(&support)
                    .await
                    .expect_err("expected 42501 for support document");
                assert!(err.matches("42501"), "expected 42501, got {err}");
                let err = register(&wiki)
                    .await
                    .expect_err("expected 42501 for wiki document");
                assert!(err.matches("42501"), "expected 42501, got {err}");
                assert_eq!(
                    db.actor(
                        &teacher,
                        &format!("select private.can_access_document({})", q(&support.document)),
                    )
                    .await?,
                    "f"
                );
                let wiki_att = db
                    .actor(
                        &teacher,
                        &format!("select public.wiki_attachments({})", q(&page)),
                    )
                    .await?;
                assert!(
                    wiki_att.contains(&wiki.version),
                    "expected wiki attachments {wiki_att} to contain {}",
                    wiki.version
                );
            }
            checks += 1;
            println!("PASS Support and wiki document history cannot acquire company invoice visibility");

            {
                let financial = fixture().await?;
                register(&financial).await?;
                let err = db
                    .sql(&share_sql(&financial))
                    .await
                    .expect_err("expected 42501 sharing financial document");
                assert!(err.matches("42501"), "expected 42501, got {err}");
                let err = db
                    .sql(&format!(
                        "update private.course_resources set version_id={}where id={}",
                        q(&financial.version),
                        q(&resource),
                    ))
                    .await
                    .expect_err("expected 42501 reassigning course resource to financial document");
                assert!(err.matches("42501"), "expected 42501, got {err}");
                assert_eq!(refs(&financial).await?, "10");
                assert_eq!(
                    db.sql(&format!(
                        "select version_id from private.course_resources where id={}",
                        q(&resource)
                    ))
                    .await?,
                    shared.version
                );
            }
            checks += 1;
            println!("PASS Registered customer PDFs reject new and reassigned course associations through the actual trigger");

            for winner in ["register", "share"] {
                let f = fixture().await?;
                let second_op = if winner == "register" {
                    "share"
                } else {
                    "register"
                };

                let make_op = |operation: &'static str| {
                    let db = db.clone();
                    let admin = admin.clone();
                    let reg_stmt = register_sql(&f);
                    let shr_stmt = share_sql(&f);
                    move |tag: String| async move {
                        if operation == "register" {
                            db.actor_with_aal(
                                &admin,
                                "aal2",
                                &format!(
                                    "set local application_name={};set local statement_timeout='7s';{reg_stmt}",
                                    q(&tag),
                                ),
                            )
                            .await
                        } else {
                            db.sql(&format!(
                                "begin;set local application_name={};set local statement_timeout='7s';{shr_stmt};commit;",
                                q(&tag),
                            ))
                            .await
                        }
                    }
                };

                let (first, second) = document_registration_race(
                    db.as_ref(),
                    &f.document,
                    make_op(winner),
                    make_op(second_op),
                )
                .await?;

                let first_val = first.expect("first operation in race must succeed");
                assert!(!first_val.is_empty(), "expected non-empty result from first race operation");
                let second_err = second.expect_err("second operation in race must fail");
                assert!(
                    second_err.matches("42501"),
                    "expected 42501 on losing operation, got {second_err}"
                );
                assert_eq!(
                    refs(&f).await?,
                    if winner == "register" { "10" } else { "01" }
                );
                assert_eq!(
                    db.sql(&format!(
                        "select kind from public.documents where id={}",
                        q(&f.document)
                    ))
                    .await?,
                    if winner == "register" {
                        "invoice"
                    } else {
                        "material"
                    }
                );
                checks += 1;
                println!("PASS Observed document-lock contract race commits only one association: {winner} first");
            }

            {
                db.sql("create extension plpgsql_check with schema extensions")
                    .await?;
                let diagnostics = db
                    .sql_json(
                        "select coalesce(jsonb_agg(to_jsonb(t)),'[]'::jsonb)from extensions.plpgsql_check_function_tb('private.guard_course_dedicated_document()'::regprocedure,relid=>'private.course_resources'::regclass)t",
                    )
                    .await?;
                assert_eq!(diagnostics, json!([]));
                for role in ["anon", "authenticated", "service_role"] {
                    assert_eq!(
                        db.sql(&format!(
                            "select has_function_privilege({},'private.guard_course_dedicated_document()','execute')",
                            q(role)
                        ))
                        .await?,
                        "f"
                    );
                }
            }
            checks += 1;
            println!("PASS Real trigger diagnostics and owner-only execution remain clean for the installed registry contract");
            println!("\n{checks} accounting/course registry contract groups passed; actual course RPC acceptance is separate.");

            Ok(())
        },
    )
    .await
    .expect("db_accounting_course failed");
}
