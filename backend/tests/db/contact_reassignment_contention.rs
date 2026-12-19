//! Ported from `scripts/contact-reassignment-contention-db-tests.mjs`.
//! Check concurrent contact assignment and reviewed reassignment on an isolated PostgreSQL clone.

use std::process::Stdio;
use std::str::FromStr;
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::{Connection, Executor, PgConnection, Row, ValueRef, postgres::PgConnectOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{collect_utf8, random_uuid};

enum WriterBackend {
    Sqlx {
        conn: PgConnection,
    },
    Docker {
        child: Box<Child>,
        stdin: ChildStdin,
        stderr_task: JoinHandle<Result<String, QaError>>,
    },
}

struct ContactLockWriter {
    backend: Option<WriterBackend>,
    finished: bool,
}

impl ContactLockWriter {
    async fn open(db: &TestDatabase, source: &str) -> Result<Self, QaError> {
        let lock_sql = format!(
            "begin;set local statement_timeout='5s';set local idle_in_transaction_session_timeout='15s';\n      select 'contact locked' from public.organisation_contacts where id={} for share;",
            q(source),
        );
        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            let rows = conn
                .fetch_all(sqlx::raw_sql(sqlx::AssertSqlSafe(lock_sql)))
                .await?;
            let locked = rows.first().is_some_and(|row| {
                row.try_get_raw(0).ok().is_some_and(|raw| {
                    !raw.is_null() && matches!(raw.as_str(), Ok("contact locked"))
                })
            });
            if !locked {
                let _ = conn.close().await;
                return Err(QaError::new(
                    "Writer did not return 'contact locked' marker",
                ));
            }
            return Ok(Self {
                backend: Some(WriterBackend::Sqlx { conn }),
                finished: false,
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
            .ok_or_else(|| QaError::new("Failed to open contact writer stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| QaError::new("Failed to open contact writer stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| QaError::new("Failed to open contact writer stderr"))?;

        let stderr_task = tokio::spawn(collect_utf8(stderr));
        let mut lines = BufReader::new(stdout).lines();

        stdin.write_all(format!("{lock_sql}\n").as_bytes()).await?;
        stdin.flush().await?;

        let wait_ready = async {
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) if line.trim() == "contact locked" => return Ok(()),
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        return Err(QaError::new(
                            "Contact writer closed before returning 'contact locked'",
                        ));
                    }
                    Err(err) => return Err(QaError::from(err)),
                }
            }
        };

        if let Err(err) = timeout(Duration::from_secs(10), wait_ready)
            .await
            .map_err(|_| QaError::new("Contact writer timed out waiting for 'contact locked'"))
            .and_then(|r| r)
        {
            let _ = stdin.write_all(b"rollback;\n\\q\n").await;
            let _ = stdin.shutdown().await;
            drop(stdin);
            let _ = child.wait().await;
            let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
            let detail = if err_text.trim().is_empty() {
                err.message
            } else {
                err_text
            };
            return Err(QaError::new(detail));
        }

        Ok(Self {
            backend: Some(WriterBackend::Docker {
                child: Box::new(child),
                stdin,
                stderr_task,
            }),
            finished: false,
        })
    }

    async fn commit_pending(&mut self, pending_run: &str, source: &str) -> Result<(), QaError> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;
        let commit_sql = format!(
            "insert into private.course_workspace_settings(run_id,contact_id,version)\n      values({},{},1);commit;\n",
            q(pending_run),
            q(source),
        );
        let Some(backend) = self.backend.take() else {
            return Ok(());
        };
        match backend {
            WriterBackend::Sqlx { mut conn } => {
                let res = conn
                    .execute(sqlx::raw_sql(sqlx::AssertSqlSafe(commit_sql)))
                    .await
                    .map(|_| ())
                    .map_err(QaError::from);
                let _ = conn.close().await;
                res
            }
            WriterBackend::Docker {
                mut child,
                mut stdin,
                stderr_task,
            } => {
                stdin.write_all(commit_sql.as_bytes()).await?;
                stdin.write_all(b"\\q\n").await?;
                stdin.shutdown().await?;
                drop(stdin);
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                if !status.success() {
                    return Err(QaError::new(if err_text.trim().is_empty() {
                        format!(
                            "Contact writer exited with status {}",
                            status.code().unwrap_or(-1)
                        )
                    } else {
                        err_text
                    }));
                }
                Ok(())
            }
        }
    }
}

#[tokio::test]
async fn db_contact_reassignment_contention() {
    if !qa::require_portal_test_mode("db_contact_reassignment_contention") {
        return;
    }

    with_default_test_database("contact_reassignment_contention", |db| async move {
        let manager = random_uuid();
        let company = random_uuid();
        let source = random_uuid();
        let replacement = random_uuid();
        let template = random_uuid();
        let existing_run = random_uuid();
        let pending_run = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values({mgr},'contention@example.invalid');
    insert into public.user_roles(user_id,role) values({mgr},'admin');
    insert into public.organisations(id,name) values({comp},'Fictional contacts company');
    insert into public.organisation_contacts(id,organisation_id,name) values
      ({src},{comp},'Fictional source'),({rep},{comp},'Fictional replacement');
    insert into public.course_templates(id,title) values({tpl},'Fictional course template');
    insert into public.course_runs(id,template_id,organisation_id) values
      ({existing},{tpl},{comp}),({pending},{tpl},{comp});
    insert into private.course_workspace_settings(run_id,contact_id,version) values({existing},{src},1);",
            mgr = q(&manager),
            comp = q(&company),
            src = q(&source),
            rep = q(&replacement),
            tpl = q(&template),
            existing = q(&existing_run),
            pending = q(&pending_run),
        ))
        .await?;

        let preview = || {
            let db = db.clone();
            let manager = manager.clone();
            let source = source.clone();
            async move {
                db.actor_json(
                    &manager,
                    &format!("select public.deletion_preview('organisation_contact',{})", q(&source)),
                )
                .await
            }
        };
        let transfer = |plan: &Value| {
            let db = db.clone();
            let manager = manager.clone();
            let replacement = replacement.clone();
            let plan_id = plan["plan_id"].as_str().unwrap_or_default().to_owned();
            async move {
                db.actor_json(
                    &manager,
                    &format!(
                        "set local lock_timeout='3s';\n    select public.reassign_organisation_contact({},{})",
                        q(&plan_id),
                        q(&replacement),
                    ),
                )
                .await
            }
        };

        let reviewed = preview().await?;
        assert_eq!(reviewed["contact_reassignment"]["course_count"], 1);

        // Hold a source contact before writing course settings, in the same order as
        // applying a training operational preset. A positive marker proves the lock.
        let mut writer = ContactLockWriter::open(&db, &source).await?;
        let err = transfer(&reviewed)
            .await
            .expect_err("expected 40001 lock contention error");
        assert!(
            err.matches("40001: Contact assignments are being edited"),
            "{err}"
        );
        writer.commit_pending(&pending_run, &source).await?;

        let err = transfer(&reviewed)
            .await
            .expect_err("expected 40001 Preview changed error");
        assert!(err.matches("40001: Preview changed"), "{err}");

        let current = preview().await?;
        assert_eq!(current["contact_reassignment"]["course_count"], 2);
        assert_eq!(
            transfer(&current).await?,
            json!({ "course_count": 2, "company_default_count": 0 })
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_workspace_settings\n    where contact_id={} and version=2",
                q(&replacement),
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where resource_id={}\n    and action='organisation.contact.reassigned'",
                q(&source),
            ))
            .await?,
            "1"
        );
        println!("PASS concurrent contact assignment commits and reassignment requires a fresh review");
        Ok(())
    })
    .await
    .expect("db_contact_reassignment_contention failed");
}
