//! Ported from `scripts/operations-authority-db-tests.mjs`.
//! Real post-wait authority regressions in an owned SQL fixture. Revocation
//! owns the caller profile and request gate first; `pg_blocking_pids` proves
//! the public operation has reached that exact transaction before it commits.
//! Native Auth tokens/Storage/browser acceptance remain separate.

use std::future::Future;
use std::process::Stdio;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use sqlx::{Connection, Either, PgConnection, Row, ValueRef, postgres::PgConnectOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::{rpc_request, rpc_response};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{collect_utf8, random_uuid};

enum HoldBackend {
    Sqlx {
        conn: PgConnection,
    },
    Docker {
        child: Box<Child>,
        stdin: ChildStdin,
        stderr_task: JoinHandle<Result<String, QaError>>,
    },
}

/// Keeps one explicitly owned transaction open until its observed waiter exists.
struct AuthorityHolder {
    pid: i64,
    backend: Option<HoldBackend>,
    finished: bool,
}

impl AuthorityHolder {
    async fn open(db: &TestDatabase, body: &str) -> Result<Self, QaError> {
        let marker = format!("authority_{}", random_uuid().replace('-', ""));
        let marker_prefix = format!("{marker}:");
        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            let stmt = format!(
                "begin;{body};select {}||pg_backend_pid();",
                q(&marker_prefix)
            );
            let mut pid: Option<i64> = None;
            {
                let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe(stmt)).fetch_many(&mut conn);
                while let Some(item) =
                    std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await
                {
                    if let Either::Right(row) = item?
                        && let Ok(raw) = row.try_get_raw(0)
                        && !raw.is_null()
                        && let Ok(text) = raw.as_str()
                        && let Some(pid_str) = text.strip_prefix(&marker_prefix)
                    {
                        pid = Some(pid_str.trim().parse::<i64>().map_err(|e| {
                            QaError::new(format!("Invalid authority holder PID '{pid_str}': {e}"))
                        })?);
                    }
                }
            }
            let pid = pid.ok_or_else(|| {
                QaError::new("Owned authority transaction did not report backend PID")
            })?;
            return Ok(Self {
                pid,
                backend: Some(HoldBackend::Sqlx { conn }),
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
            .ok_or_else(|| QaError::new("Failed to open authority holder stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| QaError::new("Failed to open authority holder stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| QaError::new("Failed to open authority holder stderr"))?;

        let stderr_task = tokio::spawn(collect_utf8(stderr));
        let mut reader = BufReader::new(stdout).lines();

        stdin
            .write_all(
                format!(
                    "begin;{body};select {}||pg_backend_pid();\n",
                    q(&marker_prefix)
                )
                .as_bytes(),
            )
            .await?;
        stdin.flush().await?;

        let wait_ready = async {
            loop {
                match reader.next_line().await {
                    Ok(Some(line)) => {
                        if let Some(pid_str) = line.strip_prefix(&marker_prefix) {
                            return pid_str.trim().parse::<i64>().map_err(|e| {
                                QaError::new(format!(
                                    "Invalid authority holder PID '{pid_str}': {e}"
                                ))
                            });
                        }
                    }
                    Ok(None) => {
                        return Err(QaError::new("Authority holder closed before readiness"));
                    }
                    Err(err) => return Err(QaError::from(err)),
                }
            }
        };

        let pid = match timeout(Duration::from_secs(10), wait_ready)
            .await
            .map_err(|_| QaError::new("Owned authority transaction not ready"))
            .and_then(|r| r)
        {
            Ok(pid) => pid,
            Err(err) => {
                drop(stdin);
                let _ = child.kill().await;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                return Err(QaError::new(if err_text.trim().is_empty() {
                    err.message
                } else {
                    err_text
                }));
            }
        };

        Ok(Self {
            pid,
            backend: Some(HoldBackend::Docker {
                child: Box::new(child),
                stdin,
                stderr_task,
            }),
            finished: false,
        })
    }

    async fn finish(mut self) -> Result<(), QaError> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;
        let Some(backend) = self.backend.take() else {
            return Ok(());
        };
        match backend {
            HoldBackend::Sqlx { mut conn } => {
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
            HoldBackend::Docker {
                mut child,
                mut stdin,
                stderr_task,
            } => {
                stdin.write_all(b"commit;\n\\q\n").await?;
                stdin.shutdown().await?;
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                if !status.success() {
                    return Err(QaError::new(if err_text.trim().is_empty() {
                        "Owned authority transaction failed".to_owned()
                    } else {
                        err_text
                    }));
                }
                Ok(())
            }
        }
    }
}

/// Requires this operation to be blocked by the exact revocation backend.
async fn wait_blocked(db: &TestDatabase, request: &str, holder: i64) -> Result<(), QaError> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let query = format!(
        "select exists(select 1 from pg_stat_activity where datname = current_database() and pid <> pg_backend_pid() and position({} in query) > 0 and {holder} = any (pg_blocking_pids(pid)))",
        q(request),
    );
    while Instant::now() < deadline {
        if db.sql(&query).await? == "t" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err(QaError::new(
        "The public operation never waited for its exact revocation transaction",
    ))
}

async fn call(
    db: &TestDatabase,
    who: &str,
    expression: &str,
    aal: &str,
) -> Result<String, QaError> {
    db.actor_with_aal(who, aal, &format!("select {expression}"))
        .await
}

async fn call_json(
    db: &TestDatabase,
    who: &str,
    expression: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let raw = call(db, who, expression, aal).await?;
    Ok(serde_json::from_str(&raw)?)
}

fn parse_rpc_string(rpc_name: &str, raw: &str) -> Result<String, QaError> {
    let val: Value = serde_json::from_str(raw)?;
    rpc_response(rpc_name, 200, &val)?;
    val.as_str()
        .map(str::to_owned)
        .ok_or_else(|| QaError::new(format!("{rpc_name}: expected JSON string response")))
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

/// Real account mutation stays uncommitted while the operation sees its old
/// role. Holding both gates accepts either correct guard placement, without
/// forcing a profile/request lock inversion after the implementation changes.
async fn revoked_while_waiting<F, Fut>(
    db: &Arc<TestDatabase>,
    admin: &str,
    who: &str,
    request: &str,
    gate: &str,
    revoke: &str,
    operation: F,
) -> Result<Result<String, QaError>, QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<String, QaError>> + Send + 'static,
{
    let claims = json!({
        "sub": admin,
        "aal": "aal1",
        "role": "authenticated",
    })
    .to_string();
    let holder = AuthorityHolder::open(
        db,
        &format!(
            "select 1 from public.profiles where id={} for update;select pg_advisory_xact_lock(pg_catalog.hashtextextended({},0));set local role authenticated;set local request.jwt.claims={};select {revoke};reset role",
            q(who),
            q(gate),
            q(&claims),
        ),
    )
    .await?;
    let pending = tokio::spawn(operation());
    let wait_res = wait_blocked(db, request, holder.pid).await;
    let finish_res = holder.finish().await;
    wait_res?;
    finish_res?;
    pending
        .await
        .map_err(|e| QaError::new(format!("waiting operation panicked: {e}")))
}

fn assert_denied(outcome: Result<String, QaError>) {
    let err = outcome.expect_err("A winning revocation must deny the waiting public operation");
    assert!(
        err.matches("42501"),
        "A winning revocation must deny the waiting public operation, got: {err}"
    );
}

#[tokio::test]
async fn db_operations_authority() {
    if !qa::require_portal_test_mode("db_operations_authority") {
        return;
    }

    with_default_test_database("operations_authority", |db| async move {
        let admin = random_uuid();
        let original = random_uuid();
        let successor = random_uuid();
        let manager = random_uuid();
        let requester = random_uuid();
        let all_users = [&admin, &original, &successor, &manager, &requester];

        let user_values = all_users
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let user_ids_in = all_users.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
        db.sql(&format!(
            "insert into auth.users(id,email)values {user_values};insert into public.user_roles(user_id,role)values({},'admin'),({},'lecturer'),({},'lecturer'),({},'management'),({},'lecturer');update public.profiles set active=true where id in ({user_ids_in});",
            q(&admin),
            q(&original),
            q(&successor),
            q(&manager),
            q(&requester),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&original, &successor, &requester], true).await?;

        let mut checks = 0usize;

        check(
            "Organisation and contact write contracts match scoped persisted IDs",
            &mut checks,
            || {
                let db = db.clone();
                let admin = admin.clone();
                let original = original.clone();
                async move {
                    let organisation = json!({
                        "p_id": null,
                        "p_payload": {
                            "name": "Fictional training studio",
                            "time_zone": "Australia/Brisbane",
                            "tags": ["Training"],
                            "private_notes": "Private fictional memo",
                        },
                    });
                    rpc_request("save_organisation", &organisation)?;
                    let org = parse_rpc_string(
                        "save_organisation",
                        &call(
                            &db,
                            &admin,
                            &format!(
                                "to_jsonb(public.save_organisation(null,{}::jsonb))",
                                q(&organisation["p_payload"].to_string()),
                            ),
                            "aal1",
                        )
                        .await?,
                    )?;

                    let contact = json!({
                        "p_id": null,
                        "p_organisation_id": org,
                        "p_payload": {
                            "name": "Fictional coordinator",
                            "email": "coordinator@example.invalid",
                            "notes": null,
                        },
                    });
                    rpc_request("save_organisation_contact", &contact)?;
                    let contact_payload_json = contact["p_payload"].to_string();
                    let write = |id: Option<&str>, target: &str| {
                        let id_sql = match id {
                            Some(v) => q(v),
                            None => "null".to_owned(),
                        };
                        format!(
                            "to_jsonb(public.save_organisation_contact({id_sql},{},{}::jsonb))",
                            q(target),
                            q(&contact_payload_json),
                        )
                    };

                    let row = parse_rpc_string(
                        "save_organisation_contact",
                        &call(&db, &admin, &write(None, &org), "aal1").await?,
                    )?;
                    assert_eq!(
                        parse_rpc_string(
                            "save_organisation_contact",
                            &call(&db, &admin, &write(Some(&row), &org), "aal1").await?,
                        )?,
                        row
                    );
                    assert_rejects(
                        call(&db, &original, &write(Some(&row), &org), "aal1").await,
                        "42501",
                    );

                    let other = random_uuid();
                    db.sql(&format!(
                        "insert into public.organisations(id,name) values ({},'Fictional second studio')",
                        q(&other)
                    ))
                    .await?;
                    assert_rejects(
                        call(&db, &admin, &write(Some(&row), &other), "aal1").await,
                        "22023",
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select organisation_id from public.organisation_contacts where id={}",
                            q(&row)
                        ))
                        .await?,
                        org
                    );
                    Ok(())
                }
            },
        )
        .await?;

        check(
            "Premium organisation creation is atomic and safe to retry with Management",
            &mut checks,
            || {
                let db = db.clone();
                let admin = admin.clone();
                let original = original.clone();
                let manager = manager.clone();
                async move {
                    let request = random_uuid();
                    let title = "Fictional Premium studio";
                    let payload = json!({
                        "name": title,
                        "premium_request_id": request,
                    });
                    let save = |row: Value, id: Option<&str>| -> Result<String, QaError> {
                        let input = json!({
                            "p_id": id,
                            "p_payload": row,
                        });
                        rpc_request("save_organisation", &input)?;
                        let id_sql = match id {
                            Some(v) => q(v),
                            None => "null".to_owned(),
                        };
                        Ok(format!(
                            "to_jsonb(public.save_organisation({id_sql},{}::jsonb))",
                            q(&input["p_payload"].to_string()),
                        ))
                    };

                    assert_rejects(
                        call(&db, &original, &save(payload.clone(), None)?, "aal1").await,
                        "42501",
                    );
                    let mut archived_payload = payload.clone();
                    archived_payload["archived"] = json!(true);
                    assert_rejects(
                        call(&db, &admin, &save(archived_payload, None)?, "aal1").await,
                        "22023",
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.organisations where name={}",
                            q(title)
                        ))
                        .await?,
                        "0"
                    );

                    let expr1 = save(payload.clone(), None)?;
                    let expr2 = save(payload.clone(), None)?;
                    let (first_res, second_res) = tokio::join!(
                        call(&db, &manager, &expr1, "aal1"),
                        call(&db, &manager, &expr2, "aal1"),
                    );
                    let id = parse_rpc_string("save_organisation", &first_res?)?;
                    assert_eq!(parse_rpc_string("save_organisation", &second_res?)?, id);
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.organisations where name={}",
                            q(title)
                        ))
                        .await?,
                        "1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select enabled::text || ':' || version from private.company_premium_settings where organisation_id={}",
                            q(&id)
                        ))
                        .await?,
                        "true:1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from private.company_premium_audit where organisation_id={} and result='updated'",
                            q(&id)
                        ))
                        .await?,
                        "1"
                    );
                    assert_rejects(
                        call(&db, &admin, &save(payload, Some(&id))?, "aal1").await,
                        "22023",
                    );
                    let standard_expr = save(json!({ "name": "Fictional standard studio" }), None)?;
                    let standard_id = parse_rpc_string(
                        "save_organisation",
                        &call(&db, &manager, &standard_expr, "aal1").await?,
                    )?;
                    assert_eq!(
                        db.sql(&format!(
                            "select private.company_premium_enabled({})",
                            q(&standard_id)
                        ))
                        .await?,
                        "f"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        check(
            "Standalone course ownership follows the draft until tenant records exist",
            &mut checks,
            || {
                let db = db.clone();
                let admin = admin.clone();
                async move {
                    let source_client = random_uuid();
                    let destination_client = random_uuid();
                    let learner = random_uuid();
                    let source_company = random_uuid();
                    let destination_company = random_uuid();
                    let template = random_uuid();

                    let client_values = [&source_client, &destination_client, &learner]
                        .iter()
                        .map(|id| {
                            format!("({},{},now())", q(id), q(&format!("{id}@example.invalid")))
                        })
                        .collect::<Vec<_>>()
                        .join(",");
                    db.sql(&format!(
                        "
          insert into auth.users(id,email,email_confirmed_at) values
            {client_values};
          insert into public.user_roles(user_id,role) values
            ({},'client'),({},'client'),({},'participant');
          insert into public.organisations(id,name) values
            ({},'Fictional originating company'),({},'Fictional receiving company');
          insert into public.client_organisation_memberships(user_id,organisation_id) values
            ({},{}),({},{});
          insert into public.course_templates(id,title) values ({},'Fictional standalone course');
        ",
                        q(&source_client),
                        q(&destination_client),
                        q(&learner),
                        q(&source_company),
                        q(&destination_company),
                        q(&source_client),
                        q(&source_company),
                        q(&destination_client),
                        q(&destination_company),
                        q(&template),
                    ))
                    .await?;

                    for company in [&source_company, &destination_company] {
                        let link = random_uuid();
                        db.sql(&format!(
                            "
              insert into private.company_participant_link_requests
                (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
              select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day'
                from public.profiles where id={};
              insert into private.company_participant_memberships
                (organisation_id,user_id,status,link_request_id,invited_by,joined_at)
              values ({},{},'active',{}, {},now());
            ",
                            q(&link),
                            q(company),
                            q(&admin),
                            q(&random_uuid()),
                            q(&learner),
                            q(company),
                            q(&learner),
                            q(&link),
                            q(&admin),
                        ))
                        .await?;
                        call(
                            &db,
                            &admin,
                            &format!(
                                "public.set_company_premium({},true,0,{})",
                                q(company),
                                q(&random_uuid())
                            ),
                            "aal1",
                        )
                        .await?;
                    }

                    let planning = json!({
                        "template_id": template,
                        "organisation_id": source_company,
                        "time_zone": "UTC",
                        "delivery_type": "online",
                        "venue": "",
                        "published": false,
                        "exam_required": true,
                        "sessions": [{ "starts_at": "2062-06-05T10:00:00Z", "ends_at": "2062-06-05T12:00:00Z" }],
                    });
                    let save = |id: Option<&str>, patch: Map<String, Value>| -> String {
                        let mut merged = planning.as_object().cloned().unwrap_or_default();
                        for (k, v) in patch {
                            merged.insert(k, v);
                        }
                        let id_sql = match id {
                            Some(v) => q(v),
                            None => "null".to_owned(),
                        };
                        format!(
                            "public.save_course_run({id_sql},{}::jsonb)",
                            q(&Value::Object(merged).to_string())
                        )
                    };

                    let draft = call(&db, &admin, &save(None, Map::new()), "aal1").await?;
                    let first_session = db
                        .sql(&format!(
                            "select id from public.course_sessions where course_run_id={}",
                            q(&draft)
                        ))
                        .await?;
                    let mut patch = Map::new();
                    patch.insert("organisation_id".to_owned(), json!(destination_company));
                    assert_eq!(
                        call(&db, &admin, &save(Some(&draft), patch), "aal1").await?,
                        draft
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select organisation_id from public.course_runs where id={}",
                            q(&draft)
                        ))
                        .await?,
                        destination_company
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select id from public.course_sessions where course_run_id={}",
                            q(&draft)
                        ))
                        .await?,
                        first_session
                    );

                    let used = call(&db, &admin, &save(None, Map::new()), "aal1").await?;
                    let document = random_uuid();
                    let version = random_uuid();
                    let request = random_uuid();
                    let file_name = "Fictional company material.txt";
                    let obj_path = format!("{source_client}/{document}/{version}");
                    let hash = "a".repeat(64);
                    db.sql(&format!(
                        "
          insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
          values ({},{},{},'personal','material',{},'text/plain',3,'clean',{});
          insert into public.document_versions
            (id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
          values ({},{},{},{},1,
            {},{},'text/plain',3,'clean',{});
          update public.documents set current_version_id={} where id={};
        ",
                        q(&document),
                        q(&source_client),
                        q(&source_client),
                        q(file_name),
                        q(&request),
                        q(&version),
                        q(&document),
                        q(&source_client),
                        q(&request),
                        q(&obj_path),
                        q(file_name),
                        q(&hash),
                        q(&version),
                        q(&document),
                    ))
                    .await?;

                    let share_val = call_json(
                        &db,
                        &source_client,
                        &format!(
                            "public.course_workspace_action(
          {},'resource_share',{},0
        )",
                            q(&used),
                            q(&json!({
                                "version_id": version,
                                "category": "material",
                                "audience": "client",
                            })
                            .to_string()),
                        ),
                        "aal1",
                    )
                    .await?;
                    let share = share_val["id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("share id missing"))?
                        .to_owned();

                    assert_eq!(
                        call_json(
                            &db,
                            &source_client,
                            &format!("public.course_document_access('resource',{})", q(&share)),
                            "aal1",
                        )
                        .await?["id"],
                        version
                    );
                    let kept_session = db
                        .sql(&format!(
                            "select id from public.course_sessions where course_run_id={}",
                            q(&used)
                        ))
                        .await?;
                    let mut venue_patch = Map::new();
                    venue_patch.insert("venue".to_owned(), json!("Updated fictional room"));
                    assert_eq!(
                        call(&db, &admin, &save(Some(&used), venue_patch), "aal1").await?,
                        used
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select venue from public.course_runs where id={}",
                            q(&used)
                        ))
                        .await?,
                        "Updated fictional room"
                    );
                    let mut lock_patch = Map::new();
                    lock_patch.insert("organisation_id".to_owned(), json!(destination_company));
                    let lock_err = call(&db, &admin, &save(Some(&used), lock_patch), "aal1")
                        .await
                        .expect_err("expected PT409 course_company_locked");
                    assert!(
                        lock_err.matches("PT409")
                            && lock_err.message.contains("course_company_locked"),
                        "expected PT409.*course_company_locked, got: {lock_err}"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select organisation_id from public.course_runs where id={}",
                            q(&used)
                        ))
                        .await?,
                        source_company
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select id from public.course_sessions where course_run_id={}",
                            q(&used)
                        ))
                        .await?,
                        kept_session
                    );
                    assert_eq!(
                        call_json(
                            &db,
                            &source_client,
                            &format!("public.course_document_access('resource',{})", q(&share)),
                            "aal1",
                        )
                        .await?["id"],
                        version
                    );
                    assert_rejects(
                        call_json(
                            &db,
                            &destination_client,
                            &format!("public.course_document_access('resource',{})", q(&share)),
                            "aal1",
                        )
                        .await,
                        "42501",
                    );

                    // A waiting single enrolment must use the company after the planner's
                    // lock. The fictional learner remains eligible in both companies.
                    let waiting_course =
                        call(&db, &admin, &save(None, Map::new()), "aal1").await?;
                    let mut move_patch = Map::new();
                    move_patch.insert("organisation_id".to_owned(), json!(destination_company));
                    move_patch.insert("published".to_owned(), json!(true));
                    let move_sql = save(Some(&waiting_course), move_patch);
                    let claims = json!({
                        "sub": admin,
                        "aal": "aal1",
                        "role": "authenticated",
                    })
                    .to_string();
                    let holder = AuthorityHolder::open(
                        &db,
                        &format!(
                            "
          set local role authenticated;
          set local request.jwt.claims={};
          select {move_sql};
          reset role
        ",
                            q(&claims),
                        ),
                    )
                    .await?;
                    let db_enrol = db.clone();
                    let wc_enrol = waiting_course.clone();
                    let sc_enrol = source_client.clone();
                    let lr_enrol = learner.clone();
                    let waiting_task = tokio::spawn(async move {
                        call(
                            &db_enrol,
                            &sc_enrol,
                            &format!(
                                "public.manage_course_enrolment({},{},'enrolled')",
                                q(&wc_enrol),
                                q(&lr_enrol)
                            ),
                            "aal1",
                        )
                        .await
                    });
                    let wait_res = wait_blocked(&db, &waiting_course, holder.pid).await;
                    let finish_res = holder.finish().await;
                    wait_res?;
                    finish_res?;
                    let outcome = waiting_task
                        .await
                        .map_err(|e| QaError::new(format!("waiting enrolment panicked: {e}")))?;
                    assert_rejects(outcome, "42501");
                    assert_eq!(
                        db.sql(&format!(
                            "select organisation_id from public.course_runs where id={}",
                            q(&waiting_course)
                        ))
                        .await?,
                        destination_company
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.course_enrolments where course_run_id={}",
                            q(&waiting_course)
                        ))
                        .await?,
                        "0"
                    );
                    call(
                        &db,
                        &destination_client,
                        &format!(
                            "public.manage_course_enrolment({},{},'enrolled')",
                            q(&waiting_course),
                            q(&learner)
                        ),
                        "aal1",
                    )
                    .await?;
                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.course_enrolments
          where course_run_id={} and user_id={}",
                            q(&waiting_course),
                            q(&learner)
                        ))
                        .await?,
                        "enrolled"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let roles = |who: &str, role: &str| {
            format!(
                "public.set_account_roles({},array[{}]::text[])",
                q(who),
                q(role)
            )
        };
        let status = |who: &str, active: bool| format!("public.set_user_active({},{active})", q(who));

        let job_payload = json!({
            "title": "Fictional authority replacement",
            "customer_name": "Fictional authority academy",
            "delivery_type": "online",
            "location": "https://example.invalid/class",
            "status": "published",
            "amount": 100,
            "total_amount": 100,
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "terms": "Fictional retained consent",
            "requires_contract": false,
            "sessions": [{ "starts_at": "2049-01-01T08:00Z", "ends_at": "2049-01-01T09:00Z" }],
        });
        let job = call(
            &db,
            &admin,
            &format!("public.create_job({})", q(&job_payload.to_string())),
            "aal1",
        )
        .await?;
        let first = call_json(
            &db,
            &original,
            &format!("public.claim_job({},{},1)", q(&job), q(&random_uuid())),
            "aal1",
        )
        .await?;
        assert_eq!(first["status"], "confirmed");
        let first_claim_id = first["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim_id missing from claim_job"))?
            .to_owned();
        let offer = call(
            &db,
            &original,
            &format!(
                "public.request_replacement({},'Fictional scheduling conflict','open','{{}}',false,{})",
                q(&first_claim_id),
                q(&random_uuid())
            ),
            "aal1",
        )
        .await?;
        let replacement_request = random_uuid();
        let receipt = call_json(
            &db,
            &successor,
            &format!(
                "public.claim_replacement({},1,1,{})",
                q(&offer),
                q(&replacement_request)
            ),
            "aal1",
        )
        .await?;
        assert_eq!(receipt["status"], "confirmed");
        let receipt_claim_id = receipt["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim_id missing from claim_replacement"))?
            .to_owned();
        let receipt_before = db
            .sql(&format!(
                "select result::text from private.replacement_requests where actor_id={} and request_id={}",
                q(&successor),
                q(&replacement_request)
            ))
            .await?;

        // Compare complete persisted business rows, including any installed revenue
        // and invoice entries. An empty ledger remains explicitly empty; this legacy
        // net fixture does not invent commissioned revenue for a stronger assertion.
        let handover_state = || {
            let db = db.clone();
            let job = job.clone();
            let offer = offer.clone();
            let first_claim_id = first_claim_id.clone();
            async move {
                db.sql_json(&format!(
                    "select jsonb_build_object(
      'job',(select to_jsonb(j) from public.jobs j where j.id={}),
      'claims',(select coalesce(jsonb_agg(to_jsonb(c) order by c.id),'[]'::jsonb) from public.job_claims c where c.job_id={}),
      'allocations',(select coalesce(jsonb_agg(to_jsonb(s) order by s.id),'[]'::jsonb) from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id={}),
      'revenue',(select coalesce(jsonb_agg(to_jsonb(l) order by l.claim_id),'[]'::jsonb) from private.claim_revenue_ledger l where l.job_id={}),
      'commission',(select coalesce(jsonb_agg(to_jsonb(o) order by o.job_id),'[]'::jsonb) from private.job_commission_offers o where o.job_id={}),
      'claim_events',(select coalesce(jsonb_agg(to_jsonb(e) order by e.id),'[]'::jsonb) from public.claim_events e join public.job_claims c on c.id=e.claim_id where c.job_id={}),
      'invoice_items',(select coalesce(jsonb_agg(to_jsonb(i) order by i.invoice_id,i.claim_id),'[]'::jsonb) from public.invoice_items i join public.job_claims c on c.id=i.claim_id where c.job_id={}),
      'replacement_offers',(select coalesce(jsonb_agg(to_jsonb(o) order by o.id),'[]'::jsonb) from private.replacement_offers o join public.job_claims c on c.id=o.original_claim_id where c.job_id={}),
      'replacement_receipts',(select coalesce(jsonb_agg(to_jsonb(r) order by r.actor_id,r.request_id),'[]'::jsonb) from private.replacement_requests r where r.payload->>'offer'={} or r.payload->>'claim'={})
    )",
                    q(&job),
                    q(&job),
                    q(&job),
                    q(&job),
                    q(&job),
                    q(&job),
                    q(&job),
                    q(&job),
                    q(&offer),
                    q(&first_claim_id),
                ))
                .await
            }
        };

        let business_before = handover_state().await?;
        assert_eq!(
            business_before["claims"].as_array().map(Vec::len),
            Some(2)
        );
        assert_eq!(
            business_before["allocations"].as_array().map(Vec::len),
            Some(2)
        );
        assert!(
            business_before["claim_events"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        );

        for change in ["role", "suspension"] {
            let label = format!(
                "a winning {change} withdrawal prevents a waiting replacement retry from returning its stored success"
            );
            let revoke_sql = if change == "role" {
                roles(&successor, "guest")
            } else {
                status(&successor, false)
            };
            let restore_sql = if change == "role" {
                roles(&successor, "lecturer")
            } else {
                status(&successor, true)
            };
            check(&label, &mut checks, || {
                let db = db.clone();
                let admin = admin.clone();
                let successor = successor.clone();
                let offer = offer.clone();
                let replacement_request = replacement_request.clone();
                let receipt_before = receipt_before.clone();
                let receipt_claim_id = receipt_claim_id.clone();
                let business_before = business_before.clone();
                let gate = format!("replacement:{successor}{replacement_request}");
                async move {
                    let db_op = db.clone();
                    let succ_op = successor.clone();
                    let offer_op = offer.clone();
                    let req_op = replacement_request.clone();
                    let result = revoked_while_waiting(
                        &db,
                        &admin,
                        &successor,
                        &replacement_request,
                        &gate,
                        &revoke_sql,
                        move || async move {
                            call(
                                &db_op,
                                &succ_op,
                                &format!(
                                    "public.claim_replacement({},1,1,{})",
                                    q(&offer_op),
                                    q(&req_op)
                                ),
                                "aal1",
                            )
                            .await
                        },
                    )
                    .await?;
                    assert_denied(result);
                    assert_eq!(
                        db.sql(&format!(
                            "select result::text from private.replacement_requests where actor_id={} and request_id={}",
                            q(&successor),
                            q(&replacement_request)
                        ))
                        .await?,
                        receipt_before
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.job_claims where id={}",
                            q(&receipt_claim_id)
                        ))
                        .await?,
                        "confirmed"
                    );
                    assert_eq!(handover_state().await?, business_before);
                    call(&db, &admin, &restore_sql, "aal1").await?;
                    Ok(())
                }
            })
            .await?;
        }

        let run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id={}",
                q(&job)
            ))
            .await?;
        check(
            "course management revoked during the preparation gate wait cannot confirm a schedule",
            &mut checks,
            || {
                let db = db.clone();
                let admin = admin.clone();
                let manager = manager.clone();
                let run = run.clone();
                let revoke_sql = roles(&manager, "guest");
                let restore_sql = roles(&manager, "management");
                async move {
                    let request = random_uuid();
                    let gate = format!("course-readiness:{run}");
                    let db_op = db.clone();
                    let mgr_op = manager.clone();
                    let run_op = run.clone();
                    let req_op = request.clone();
                    let result = revoked_while_waiting(
                        &db,
                        &admin,
                        &manager,
                        &request,
                        &gate,
                        &revoke_sql,
                        move || async move {
                            call(
                                &db_op,
                                &mgr_op,
                                &format!(
                                    "public.confirm_course_sessions({},0,{})",
                                    q(&run_op),
                                    q(&req_op)
                                ),
                                "aal1",
                            )
                            .await
                        },
                    )
                    .await?;
                    assert_denied(result);
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from private.course_readiness_requests where actor_id={} and request_id={}",
                            q(&manager),
                            q(&request)
                        ))
                        .await?,
                        "0"
                    );
                    call(&db, &admin, &restore_sql, "aal1").await?;
                    Ok(())
                }
            },
        )
        .await?;

        let ticket_request = random_uuid();
        let ticket_payload = q(&json!({
            "title": "Fictional waiting support question",
            "category": "technical",
            "description": "Fictional private authority check",
        })
        .to_string());
        let ticket = call(
            &db,
            &requester,
            &format!(
                "public.create_support_ticket({ticket_payload},{})",
                q(&ticket_request)
            ),
            "aal1",
        )
        .await?;

        check(
            "revoked support management cannot append an internal note after waiting",
            &mut checks,
            || {
                let db = db.clone();
                let admin = admin.clone();
                let manager = manager.clone();
                let ticket = ticket.clone();
                let revoke_sql = roles(&manager, "guest");
                async move {
                    let request = random_uuid();
                    let gate = format!("support:{manager}");
                    let db_op = db.clone();
                    let mgr_op = manager.clone();
                    let ticket_op = ticket.clone();
                    let req_op = request.clone();
                    let result = revoked_while_waiting(
                        &db,
                        &admin,
                        &manager,
                        &request,
                        &gate,
                        &revoke_sql,
                        move || async move {
                            call(
                                &db_op,
                                &mgr_op,
                                &format!(
                                    "public.update_support_ticket({},'internal_note',{},1,{})",
                                    q(&ticket_op),
                                    q(&json!({ "body": "Fictional confidential internal note" })
                                        .to_string()),
                                    q(&req_op)
                                ),
                                "aal1",
                            )
                            .await
                        },
                    )
                    .await?;
                    assert_denied(result);
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from private.support_messages where ticket_id={} and internal",
                            q(&ticket)
                        ))
                        .await?,
                        "0"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        check(
            "a suspended requester cannot retrieve a waiting support-create retry receipt",
            &mut checks,
            || {
                let db = db.clone();
                let admin = admin.clone();
                let requester = requester.clone();
                let ticket_request = ticket_request.clone();
                let ticket_payload = ticket_payload.clone();
                let revoke_sql = status(&requester, false);
                async move {
                    let gate = format!("support:{requester}");
                    let db_op = db.clone();
                    let reqr_op = requester.clone();
                    let payload_op = ticket_payload.clone();
                    let req_op = ticket_request.clone();
                    let result = revoked_while_waiting(
                        &db,
                        &admin,
                        &requester,
                        &ticket_request,
                        &gate,
                        &revoke_sql,
                        move || async move {
                            call(
                                &db_op,
                                &reqr_op,
                                &format!(
                                    "public.create_support_ticket({payload_op},{})",
                                    q(&req_op)
                                ),
                                "aal1",
                            )
                            .await
                        },
                    )
                    .await?;
                    assert_denied(result);
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from private.support_tickets where requester_id={}",
                            q(&requester)
                        ))
                        .await?,
                        "1"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        check(
            "the existing delivery profile guard rejects a suspension that wins before a draft",
            &mut checks,
            || {
                let db = db.clone();
                let admin = admin.clone();
                let successor = successor.clone();
                let receipt_claim_id = receipt_claim_id.clone();
                let revoke_sql = status(&successor, false);
                async move {
                    let allocation = db
                        .sql(&format!(
                            "select id from public.assignment_sessions where claim_id={} limit 1",
                            q(&receipt_claim_id)
                        ))
                        .await?;
                    let request = random_uuid();
                    db.sql(&format!(
                        "insert into private.delivery_records(session_id) values({});",
                        q(&allocation)
                    ))
                    .await?;
                    let draft = q(&json!({
                        "outcome": "cancelled",
                        "actual_start": null,
                        "actual_end": null,
                        "time_zone": "UTC",
                        "notes": "Fictional cancelled teaching",
                        "correction_reason": "",
                    })
                    .to_string());
                    let gate = format!("delivery-request:{successor}:{request}");
                    let db_op = db.clone();
                    let succ_op = successor.clone();
                    let alloc_op = allocation.clone();
                    let req_op = request.clone();
                    let result = revoked_while_waiting(
                        &db,
                        &admin,
                        &successor,
                        &request,
                        &gate,
                        &revoke_sql,
                        move || async move {
                            call(
                                &db_op,
                                &succ_op,
                                &format!(
                                    "public.save_delivery_draft({},0,{draft},{})",
                                    q(&alloc_op),
                                    q(&req_op)
                                ),
                                "aal1",
                            )
                            .await
                        },
                    )
                    .await?;
                    assert_denied(result);
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from private.delivery_operations where actor_id={} and request_id={}",
                            q(&successor),
                            q(&request)
                        ))
                        .await?,
                        "0"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        println!("{checks} observed post-wait operational authority groups passed.");
        Ok(())
    })
    .await
    .expect("db_operations_authority failed");
}
