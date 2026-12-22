//! Ported from `scripts/support-course-registry-db-tests.mjs` and
//! `scripts/testing/support-course-registry.mjs`.
//! Verifies optional course-registry absence and exclusive support/course
//! document registry ownership, including observed row-lock races.

use std::process::Stdio;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sqlx::{Connection, Executor, PgConnection, postgres::PgConnectOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{collect_utf8, migration_names, random_uuid, read_migration_text};

const COURSE_ABSENT_THROUGH: &str = "20261116080748";

fn assert_rejects_42501<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected 42501 rejection");
    assert!(err.matches("42501"), "expected 42501, got: {err}");
}

/// `psql` child process holding the gate transaction open inside Docker.
struct DockerGate {
    child: Child,
    stdin: Option<ChildStdin>,
    stderr_task: JoinHandle<Result<String, QaError>>,
}

enum HeldGateBackend {
    Docker(Box<DockerGate>),
    Sqlx {
        release_tx: oneshot::Sender<bool>,
        done_rx: oneshot::Receiver<Result<(), QaError>>,
    },
}

struct HeldGate {
    pid: i32,
    backend: Option<HeldGateBackend>,
}

impl HeldGate {
    async fn start(db: &TestDatabase, body: &str) -> Result<Self, QaError> {
        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            let setup_sql = format!("begin;{body};");
            timeout(
                Duration::from_secs(10),
                conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(setup_sql))),
            )
            .await
            .map_err(|_| QaError::new("Owned support/course transaction not ready"))??;
            let pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
                .fetch_one(&mut conn)
                .await?;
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
                pid,
                backend: Some(HeldGateBackend::Sqlx {
                    release_tx,
                    done_rx,
                }),
            });
        }

        let marker = format!("support_course_gate_{}", random_uuid().replace('-', ""));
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

        let marker_prefix = format!("{marker}:");
        let payload = format!(
            "begin;{body};select {}||pg_backend_pid();\n",
            q(&marker_prefix)
        );
        stdin.write_all(payload.as_bytes()).await?;
        stdin.flush().await?;

        let wait_ready = async {
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) => {
                        if let Some(pid_str) = line.strip_prefix(&marker_prefix) {
                            let pid = pid_str
                                .trim()
                                .parse::<i32>()
                                .map_err(|e| QaError::new(format!("Invalid backend pid: {e}")))?;
                            return Ok(pid);
                        }
                    }
                    Ok(None) => {
                        return Err(QaError::new(
                            "Owned support/course transaction ended before readiness",
                        ));
                    }
                    Err(err) => return Err(QaError::from(err)),
                }
            }
        };

        let pid = match timeout(Duration::from_secs(10), wait_ready).await {
            Ok(Ok(pid)) => pid,
            Ok(Err(err)) => {
                drop(stdin);
                let _ = child.wait().await;
                let stderr_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                return Err(if stderr_text.trim().is_empty() {
                    err
                } else {
                    QaError::new(stderr_text)
                });
            }
            Err(_) => {
                drop(stdin);
                let _ = child.kill().await;
                let _ = child.wait().await;
                let _ = stderr_task.await;
                return Err(QaError::new("Owned support/course transaction not ready"));
            }
        };

        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });

        Ok(Self {
            pid,
            backend: Some(HeldGateBackend::Docker(Box::new(DockerGate {
                child,
                stdin: Some(stdin),
                stderr_task,
            }))),
        })
    }

    async fn finish(&mut self) -> Result<(), QaError> {
        let Some(backend) = self.backend.take() else {
            return Ok(());
        };
        match backend {
            HeldGateBackend::Sqlx {
                release_tx,
                done_rx,
            } => {
                let _ = release_tx.send(true);
                done_rx
                    .await
                    .map_err(|_| QaError::new("Owned support/course transaction cancelled"))?
            }
            HeldGateBackend::Docker(gate) => {
                let DockerGate {
                    mut child,
                    mut stdin,
                    stderr_task,
                } = *gate;
                if let Some(mut s) = stdin.take() {
                    s.write_all(b"commit;\n\\q\n").await?;
                    s.shutdown().await?;
                }
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                if !status.success() {
                    return Err(QaError::new(if err_text.trim().is_empty() {
                        "Owned support/course transaction failed".to_owned()
                    } else {
                        err_text
                    }));
                }
                Ok(())
            }
        }
    }
}

async fn wait_blocked(db: &TestDatabase, identifier: &str, holder_pid: i32) -> Result<(), QaError> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if db
            .sql(&format!(
                "select exists(select 1 from pg_stat_activity where datname = current_database() and pid <> pg_backend_pid() and position({}in query) > 0 and {holder_pid} = any (pg_blocking_pids(pid)))",
                q(identifier),
            ))
            .await?
            == "t"
        {
            return Ok(());
        }
        sleep(Duration::from_millis(10)).await;
    }
    Err(QaError::new(
        "Expected support/course document wait was never observed",
    ))
}

fn authenticated(user: &str, body: &str) -> String {
    let claims = json!({
        "sub": user,
        "aal": "aal1",
        "role": "authenticated",
    })
    .to_string();
    format!(
        "set local role authenticated;set local request.jwt.claims={};{body}",
        q(&claims),
    )
}

async fn assert_support_course_guards(db: &TestDatabase, registry: bool) -> Result<(), QaError> {
    let helper = "private.support_document_has_course_reference(uuid)";
    let guard = "private.support_course_resource_guard()";
    for signature in [helper, guard] {
        let raw = db
            .sql(&format!(
                "select jsonb_build_object('definer', prosecdef, 'search_path', coalesce('search_path=\"\"' = any (proconfig), false), 'result', pg_get_function_result(oid))
             from pg_proc
             where oid = to_regprocedure({})",
                q(signature),
            ))
            .await?;
        assert!(
            !raw.is_empty(),
            "Missing required support registry helper: {signature}"
        );
        let facts: Value = serde_json::from_str(&raw)?;
        assert_eq!(facts["definer"], true);
        assert_eq!(facts["search_path"], true);
        assert_eq!(
            facts["result"],
            if signature == helper {
                "boolean"
            } else {
                "trigger"
            }
        );
        for role in ["anon", "authenticated", "service_role"] {
            assert_eq!(
                db.sql(&format!(
                    "select has_function_privilege({},{},'EXECUTE')",
                    q(role),
                    q(signature),
                ))
                .await?,
                "f"
            );
        }
    }
    db.sql("create extension if not exists plpgsql_check with schema extensions")
        .await?;
    assert_eq!(
        db.sql_json(&format!(
            "select coalesce(jsonb_agg(to_jsonb(t)), '[]'::jsonb)
                 from extensions.plpgsql_check_function_tb({}::regprocedure) t",
            q(helper),
        ))
        .await?,
        json!([])
    );
    if registry {
        assert_eq!(
            db.sql(&format!(
                "select count(*)
                 from pg_trigger
                 where tgrelid = 'private.course_resources'::regclass and not tgisinternal and tgfoid={}::regprocedure
                   and (tgtype:: int &23)=23
                   and tgattr::text=(select attnum::text from pg_attribute where attrelid='private.course_resources'::regclass
                   and attname='version_id')",
                q(guard),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql_json(&format!(
                "select coalesce(jsonb_agg(to_jsonb(t)), '[]'::jsonb)
                     from extensions.plpgsql_check_function_tb({}::regprocedure, 'private.course_resources'::regclass) t",
                q(guard),
            ))
            .await?,
            json!([])
        );
    }
    Ok(())
}

struct FileRecord {
    document: String,
    version: String,
    path: String,
}

struct RegistryActors {
    db: Arc<TestDatabase>,
    manager: String,
    learner: String,
    outsider: String,
}

impl RegistryActors {
    async fn seed(db: Arc<TestDatabase>) -> Result<Self, QaError> {
        let manager = random_uuid();
        let learner = random_uuid();
        let outsider = random_uuid();
        let users_values = [&manager, &learner, &outsider]
            .into_iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email) values {users_values};
        insert into public.user_roles(user_id, role)
        values ({}, 'admin'),
               ({}, 'lecturer'),
               ({}, 'lecturer');
        update public.profiles
        set display_name='Fictional registry actor';",
            q(&manager),
            q(&learner),
            q(&outsider),
        ))
        .await?;
        Ok(Self {
            db,
            manager,
            learner,
            outsider,
        })
    }

    async fn ticket(&self) -> Result<String, QaError> {
        let payload = json!({
            "title": "Fictional support registry question",
            "category": "documents",
            "description": "Fictional internal evidence must stay dedicated",
        })
        .to_string();
        self.db
            .actor(
                &self.learner,
                &format!(
                    "select public.create_support_ticket({},{})",
                    q(&payload),
                    q(&random_uuid()),
                ),
            )
            .await
    }

    async fn file(&self) -> Result<FileRecord, QaError> {
        let document = random_uuid();
        let version = random_uuid();
        let path = format!("{}/{}/{}", self.manager, document, version);
        self.db
            .sql(&format!(
                "insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
             values ({doc}, {mgr}, {mgr}, 'personal', 'material', 'Fictional internal registry evidence.txt', 'text/plain', 12, 'clean', {c1});
            insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)
            values ({ver}, {doc}, {mgr}, {c2}, 1, {pth}, 'Fictional internal registry evidence.txt', 'text/plain', 12, 'clean', repeat('a', 64));
            update public.documents
            set current_version_id={ver}where id={doc}",
                doc = q(&document),
                mgr = q(&self.manager),
                c1 = q(&random_uuid()),
                ver = q(&version),
                c2 = q(&random_uuid()),
                pth = q(&path),
            ))
            .await?;
        Ok(FileRecord {
            document,
            version,
            path,
        })
    }

    fn attach_sql(&self, ticket_id: &str, item: &FileRecord, key: &str) -> String {
        let payload = json!({
            "document_id": item.document,
            "internal": true,
        })
        .to_string();
        format!(
            "select public.update_support_ticket({},'attach',{},1,{})",
            q(ticket_id),
            q(&payload),
            q(key),
        )
    }

    async fn attach(
        &self,
        ticket_id: &str,
        item: &FileRecord,
        key: &str,
    ) -> Result<String, QaError> {
        self.db
            .actor_with_aal(
                &self.manager,
                "aal1",
                &self.attach_sql(ticket_id, item, key),
            )
            .await
    }

    async fn hidden(&self, item: &FileRecord) -> Result<(), QaError> {
        for who in [&self.learner, &self.outsider] {
            assert_eq!(
                self.db
                    .actor(
                        who,
                        &format!(
                            "select count(*)
                     from public.documents
                     where id = {}",
                            q(&item.document),
                        ),
                    )
                    .await?,
                "0"
            );
            assert_eq!(
                self.db
                    .actor(
                        who,
                        &format!(
                            "select count(*)
                     from public.document_versions
                     where id = {}",
                            q(&item.version),
                        ),
                    )
                    .await?,
                "0"
            );
        }
        Ok(())
    }
}

async fn run_support_course_absence_checks(db: &Arc<TestDatabase>) -> Result<(), QaError> {
    assert_eq!(
        db.sql("select to_regclass('private.course_resources')is null")
            .await?,
        "t"
    );
    assert_support_course_guards(db, false).await?;
    assert_eq!(
        db.sql(&format!(
            "select private.support_document_has_course_reference({})",
            q(&random_uuid()),
        ))
        .await?,
        "f"
    );
    let f = RegistryActors::seed(Arc::clone(db)).await?;
    let item = f.file().await?;
    let ticket = f.ticket().await?;
    f.attach(&ticket, &item, &random_uuid()).await?;
    f.hidden(&item).await?;
    assert_eq!(
        db.actor_with_aal(
            &f.manager,
            "aal1",
            &format!("select private.can_access_document({})", q(&item.document)),
        )
        .await?,
        "t"
    );
    assert_eq!(
        db.actor(
            &f.manager,
            &format!("select private.can_access_document({})", q(&item.document)),
        )
        .await?,
        "t"
    );
    let ticket_doc = db
        .actor_json(
            &f.learner,
            &format!("select public.support_ticket({})", q(&ticket)),
        )
        .await?;
    assert_eq!(
        ticket_doc["attachments"]
            .as_array()
            .ok_or_else(|| QaError::new("expected attachments array"))?
            .len(),
        0
    );
    println!(
        "PASS absent optional course registry: exact helpers/grants/strict body, false lookup, usable internal support attachment and requester/file denial"
    );
    Ok(())
}

async fn run_support_course_registry_checks(
    db: &Arc<TestDatabase>,
    label: &str,
    require_real_course: bool,
) -> Result<(), QaError> {
    let real = db
        .sql("select to_regprocedure('public.course_workspace_action(uuid,text,jsonb,integer)')is not null and to_regprocedure('public.course_document_access(text,uuid)')is not null")
        .await?
        == "t";
    if require_real_course {
        assert!(
            real,
            "Pinned PR17 prerequisite missing: actual public course action/document RPCs required"
        );
    }
    assert_eq!(
        db.sql("select to_regclass('private.course_resources')is not null")
            .await?,
        "t",
        "A real or explicitly synthetic optional registry is required"
    );
    assert_support_course_guards(db, true).await?;
    let mut groups: usize = 1;
    println!(
        "PASS {label}: exact owner-only signatures, INSERT/UPDATE-OF hook and zero strict function/trigger diagnostics"
    );

    let f = RegistryActors::seed(Arc::clone(db)).await?;
    let mut run: Option<String> = None;
    if real {
        let sessions: Vec<Value> = [1, 2]
            .into_iter()
            .map(|day| {
                json!({
                    "starts_at": format!("2068-01-0{day}T08:00:00Z"),
                    "ends_at": format!("2068-01-0{day}T09:00:00Z"),
                })
            })
            .collect();
        let payload = json!({
            "title": "Fictional isolated course registry",
            "customer_name": "Fictional registry academy",
            "delivery_type": "online",
            "location": "https://example.invalid/registry",
            "time_zone": "UTC",
            "status": "published",
            "amount": 100,
            "total_amount": 200,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Fictional immutable course terms",
            "requires_contract": false,
            "sessions": sessions,
        })
        .to_string();
        let job = db
            .actor_with_aal(
                &f.manager,
                "aal1",
                &format!("select public.create_job({})", q(&payload)),
            )
            .await?;
        let course_run_id = db
            .sql(&format!(
                "select course_run_id
                         from public.jobs
                         where id = {}",
                q(&job),
            ))
            .await?;
        let has_premium = db
            .sql("select to_regprocedure('public.set_company_premium(uuid,boolean,integer,uuid)') is not null")
            .await?;
        if has_premium == "t" {
            let organisation = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name)
                values({},'Fictional registry academy');
                update public.course_runs set organisation_id={} where id={};",
                q(&organisation),
                q(&organisation),
                q(&course_run_id),
            ))
            .await?;
            db.actor(
                &f.manager,
                &format!(
                    "select public.set_company_premium({},true,0,{})",
                    q(&organisation),
                    q(&random_uuid()),
                ),
            )
            .await?;
        }
        run = Some(course_run_id);
    }

    let share_sql = |item: &FileRecord, tag: &str| -> String {
        if let Some(ref run_id) = run {
            let args = json!({
                "version_id": item.version,
                "audience": "participants",
                "category": "material",
            })
            .to_string();
            format!(
                "/*{tag}*/select public.course_workspace_action({},'resource_share',{},0)",
                q(run_id),
                q(&args),
            )
        } else {
            format!(
                "/*{tag}*/insert into private.course_resources(version_id)values({})returning jsonb_build_object('id',id)",
                q(&item.version),
            )
        }
    };

    let share = |item: &FileRecord, tag: &str| {
        let db = Arc::clone(db);
        let manager = f.manager.clone();
        let stmt = share_sql(item, tag);
        async move {
            let raw = if real {
                db.actor_with_aal(&manager, "aal1", &stmt).await?
            } else {
                db.sql(&stmt).await?
            };
            let parsed: Value = serde_json::from_str(&raw)?;
            parsed["id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("expected id from share"))
        }
    };

    let remove = |id: &str| {
        let db = Arc::clone(db);
        let manager = f.manager.clone();
        let run = run.clone();
        let id = id.to_owned();
        async move {
            if let Some(run_id) = run {
                let args = json!({ "id": id }).to_string();
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select public.course_workspace_action({},'resource_remove',{},0)",
                        q(&run_id),
                        q(&args),
                    ),
                )
                .await
            } else {
                db.sql(&format!(
                    "update private.course_resources
                 set removed_at=clock_timestamp()
                 where id = {}",
                    q(&id),
                ))
                .await
            }
        }
    };

    let gateway = |id: &str, item: &FileRecord, allowed: bool| {
        let db = Arc::clone(db);
        let manager = f.manager.clone();
        let outsider = f.outsider.clone();
        let id = id.to_owned();
        let doc_id = item.document.clone();
        let ver_id = item.version.clone();
        let path = item.path.clone();
        async move {
            if !real {
                return Ok::<(), QaError>(());
            }
            if allowed {
                let record = db
                    .actor_json(
                        &manager,
                        &format!(
                            "select public.course_document_access('resource',{})",
                            q(&id)
                        ),
                    )
                    .await?;
                assert_eq!(record["id"], ver_id);
                assert_eq!(record["document_id"], doc_id);
                assert_eq!(record["object_path"], path);
                assert_rejects_42501(
                    db.actor(
                        &outsider,
                        &format!(
                            "select public.course_document_access('resource',{})",
                            q(&id)
                        ),
                    )
                    .await,
                );
            } else {
                assert_rejects_42501(
                    db.actor(
                        &outsider,
                        &format!(
                            "select public.course_document_access('resource',{})",
                            q(&id)
                        ),
                    )
                    .await,
                );
            }
            Ok(())
        }
    };

    // Group 1: course-first live reference refuses internal support dedication without changing either record
    {
        let item = f.file().await?;
        let ticket = f.ticket().await?;
        let id = share(&item, "").await?;
        f.hidden(&item).await?;
        gateway(&id, &item, true).await?;
        assert_rejects_42501(f.attach(&ticket, &item, &random_uuid()).await);
        assert_eq!(
            db.sql(&format!(
                "select count(*)
                     from private.support_attachments
                     where document_id = {}",
                q(&item.document),
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select version
                     from private.support_tickets
                     where id = {}",
                q(&ticket),
            ))
            .await?,
            "1"
        );
        gateway(&id, &item, true).await?;
        groups += 1;
        println!(
            "PASS {label}: course-first live reference refuses internal support dedication without changing either record"
        );
    }

    // Group 2: removed course history still refuses support dedication
    {
        let item = f.file().await?;
        let ticket = f.ticket().await?;
        let id = share(&item, "").await?;
        remove(&id).await?;
        gateway(&id, &item, false).await?;
        assert_eq!(
            db.sql(&format!(
                "select private.support_document_has_course_reference({})",
                q(&item.document),
            ))
            .await?,
            "t"
        );
        assert_rejects_42501(f.attach(&ticket, &item, &random_uuid()).await);
        assert_eq!(
            db.sql(&format!(
                "select count(*)
                     from private.course_resources
                     where version_id = {}and removed_at is not null",
                q(&item.version),
            ))
            .await?,
            "1"
        );
        groups += 1;
        let suffix = if real {
            "; installed gateway revokes the removed resource"
        } else {
            ""
        };
        println!("PASS {label}: removed course history still refuses support dedication{suffix}");
    }

    // Group 3: support-first refuses course INSERT and version UPDATE; original safe resource remains unchanged
    {
        let item = f.file().await?;
        let ticket = f.ticket().await?;
        f.attach(&ticket, &item, &random_uuid()).await?;
        f.hidden(&item).await?;
        assert_rejects_42501(share(&item, "").await);
        let safe = f.file().await?;
        let id = share(&safe, "").await?;
        assert_rejects_42501(
            db.sql(&format!(
                "update private.course_resources
                     set version_id={}where id={}",
                q(&item.version),
                q(&id),
            ))
            .await,
        );
        assert_eq!(
            db.sql(&format!(
                "select version_id
                     from private.course_resources
                     where id = {}",
                q(&id),
            ))
            .await?,
            safe.version
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*)
                     from private.course_resources
                     where version_id = {}",
                q(&item.version),
            ))
            .await?,
            "0"
        );
        gateway(&id, &safe, true).await?;
        groups += 1;
        println!(
            "PASS {label}: support-first refuses course INSERT and version UPDATE; original safe resource remains unchanged"
        );
    }

    // Group 4: observed course-first document lock winner makes the waiting support action fail atomically
    {
        let item = f.file().await?;
        let ticket = f.ticket().await?;
        let key = random_uuid();
        let gate_body = if real {
            authenticated(&f.manager, &share_sql(&item, ""))
        } else {
            share_sql(&item, "")
        };
        let mut gate = HeldGate::start(db, &gate_body).await?;
        let db_bg = Arc::clone(db);
        let manager_bg = f.manager.clone();
        let attach_stmt = f.attach_sql(&ticket, &item, &key);
        let pending = tokio::spawn(async move {
            db_bg
                .actor_with_aal(&manager_bg, "aal1", &attach_stmt)
                .await
        });

        let wait_res = wait_blocked(db, &key, gate.pid).await;
        let finish_res = gate.finish().await;
        let pending_res = pending
            .await
            .map_err(|e| QaError::new(format!("pending attach task panicked: {e}")))?;
        wait_res?;
        finish_res?;
        assert_rejects_42501(pending_res);

        assert_eq!(
            db.sql(&format!(
                "select count(*)
                     from private.support_attachments
                     where document_id = {}",
                q(&item.document),
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select version
                     from private.support_tickets
                     where id = {}",
                q(&ticket),
            ))
            .await?,
            "1"
        );
        let id = db
            .sql(&format!(
                "select id
                 from private.course_resources
                 where version_id = {}",
                q(&item.version),
            ))
            .await?;
        assert!(!id.is_empty(), "expected created course_resources id");
        gateway(&id, &item, true).await?;
        groups += 1;
        println!(
            "PASS {label}: observed course-first document lock winner makes the waiting support action fail atomically"
        );
    }

    // Group 5: observed support-first document lock winner makes the waiting course action fail atomically
    {
        let item = f.file().await?;
        let ticket = f.ticket().await?;
        let tag = random_uuid();
        let gate_body = authenticated(&f.manager, &f.attach_sql(&ticket, &item, &random_uuid()));
        let mut gate = HeldGate::start(db, &gate_body).await?;
        let db_bg = Arc::clone(db);
        let manager_bg = f.manager.clone();
        let share_stmt = share_sql(&item, &tag);
        let pending = tokio::spawn(async move {
            let raw = if real {
                db_bg
                    .actor_with_aal(&manager_bg, "aal1", &share_stmt)
                    .await?
            } else {
                db_bg.sql(&share_stmt).await?
            };
            let parsed: Value = serde_json::from_str(&raw)?;
            parsed["id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| QaError::new("expected id from share"))
        });

        let wait_res = wait_blocked(db, &tag, gate.pid).await;
        let finish_res = gate.finish().await;
        let pending_res = pending
            .await
            .map_err(|e| QaError::new(format!("pending share task panicked: {e}")))?;
        wait_res?;
        finish_res?;
        assert_rejects_42501(pending_res);

        assert_eq!(
            db.sql(&format!(
                "select count(*)
                     from private.course_resources
                     where version_id = {}",
                q(&item.version),
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select version
                     from private.support_tickets
                     where id = {}",
                q(&ticket),
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*)
                     from private.support_attachments
                     where document_id = {}and internal",
                q(&item.document),
            ))
            .await?,
            "1"
        );
        f.hidden(&item).await?;
        groups += 1;
        println!(
            "PASS {label}: observed support-first document lock winner makes the waiting course action fail atomically"
        );
    }

    let mode_note = if real {
        "installed public resource_share/resource_remove/course_document_access exercised"
    } else {
        "synthetic private registry contract only; no course RPC/Storage/Auth claim"
    };
    println!("PASS {label}: {groups} SQL registry groups; {mode_note}");
    Ok(())
}

fn discover_registry_migrations() -> (&'static str, &'static str) {
    let migration_files = migration_names().expect("migration archive must decode");
    let readiness_files: Vec<&'static str> = migration_files
        .iter()
        .copied()
        .filter(|name| name.ends_with("_course_readiness.sql"))
        .collect();
    let support_files: Vec<&'static str> = migration_files
        .iter()
        .copied()
        .filter(|name| name.ends_with("_internal_support_desk.sql"))
        .collect();
    assert_eq!(readiness_files.len(), 1);
    assert_eq!(support_files.len(), 1);
    let readiness_file = readiness_files[0];
    let support_file = support_files[0];
    let absent_prefix = format!("{COURSE_ABSENT_THROUGH}_");
    assert!(
        migration_files
            .iter()
            .any(|name| name.starts_with(&absent_prefix)),
        "The explicit historical course-absent predecessor must be present."
    );
    assert!(readiness_file < support_file);
    (readiness_file, support_file)
}

#[tokio::test]
async fn db_support_course_absent() {
    if !require_portal_test_mode("db_support_course_absent") {
        return;
    }

    let (readiness_file, support_file) = discover_registry_migrations();
    let readiness = read_migration_text(readiness_file).expect("readiness migration");
    let support = read_migration_text(support_file).expect("support migration");

    with_test_database(
        "support_course_absent",
        TestDatabaseOptions::migrations_through(COURSE_ABSENT_THROUGH),
        |db| async move {
            db.sql(readiness).await?;
            db.sql(support).await?;
            db.apply_password_only_permission_policy().await?;
            run_support_course_absence_checks(&db).await?;
            Ok(())
        },
    )
    .await
    .expect("db_support_course_absent failed");
}

#[tokio::test]
async fn db_support_course_registry() {
    if !require_portal_test_mode("db_support_course_registry") {
        return;
    }

    let (readiness_file, _) = discover_registry_migrations();

    with_test_database(
        "support_course_registry",
        TestDatabaseOptions::migrations_through(&readiness_file[..14]),
        |db| async move {
            let exists = db
                .sql("select to_regclass('private.course_resources')is not null")
                .await?
                == "t";
            if !exists {
                db.sql(
                    "create table private.course_resources
                 (
                     id         uuid primary key default gen_random_uuid(),
                     version_id uuid not null references public.document_versions (id),
                     removed_at timestamptz
                 );
                alter table private.course_resources enable row level security;
                revoke all on private.course_resources from public,anon,authenticated,service_role;",
                )
                .await?;
            } else {
                assert_eq!(
                    db.sql(
                        "select to_regprocedure('public.course_workspace_action(uuid,text,jsonb,integer)')is not null and to_regprocedure('public.course_document_access(text,uuid)')is not null",
                    )
                    .await?,
                    "t",
                    "Existing real registry must have its actual public APIs"
                );
            }
            db.upgrade_to_latest().await?;
            db.apply_password_only_permission_policy().await?;
            let label = if exists {
                "current installed course RPCs"
            } else {
                "synthetic optional course registry"
            };
            run_support_course_registry_checks(&db, label, exists).await?;
            Ok(())
        },
    )
    .await
    .expect("db_support_course_registry failed");
}
