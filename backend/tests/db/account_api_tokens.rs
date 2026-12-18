//! Ported from `scripts/account-api-tokens-db-tests.mjs`.
//! Exercise account API grants, credential lifecycle and the native planning dispatcher in isolated PostgreSQL.

use std::process::Stdio;
use std::str::FromStr;
use std::time::{Duration, Instant};

use luminovia_backend::hex::is_lower_hex;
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
use crate::qa::util::{collect_utf8, random_uuid, sha256_hex};

const READ_SCOPE: &str = "planning.read";
const WRITE_SCOPE: &str = "planning.write";

fn text_array(values: &[&str]) -> String {
    let items = values.iter().map(|v| q(v)).collect::<Vec<_>>().join(",");
    format!("array[{items}]::text[]")
}

fn json_cast(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

#[derive(Clone)]
struct DecodedToken {
    id: String,
    secret: String,
    hash: String,
}

fn decode_token(receipt: &Value) -> Result<DecodedToken, QaError> {
    let credential = receipt["credential"]
        .as_str()
        .ok_or_else(|| QaError::new("receipt.credential missing"))?;
    let rest = credential
        .strip_prefix("lvp_")
        .ok_or_else(|| QaError::new(format!("credential must start with lvp_: {credential}")))?;
    let (id, secret) = rest
        .split_once('_')
        .ok_or_else(|| QaError::new(format!("credential format invalid: {credential}")))?;
    let id_valid = id.len() == 36
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-');
    assert!(
        id_valid && is_lower_hex(secret, 64),
        "credential must match ^lvp_[0-9a-f-]{{36}}_[0-9a-f]{{64}}$, got {credential}"
    );
    assert_eq!(receipt["token"]["id"], id);
    let hash = sha256_hex(secret.as_bytes());
    Ok(DecodedToken {
        id: id.to_owned(),
        secret: secret.to_owned(),
        hash,
    })
}

fn token_command(token: &DecodedToken, operation: &str, payload: &Value) -> String {
    format!(
        "select public.use_account_api_token({},{},{},{})",
        q(&token.id),
        q(&token.hash),
        q(operation),
        json_cast(payload),
    )
}

enum HeldScopeBackend {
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

struct HeldScopeTx {
    holder_name: String,
    backend: Option<HeldScopeBackend>,
}

impl HeldScopeTx {
    async fn start(db: &TestDatabase, admin: &str, manager: &str) -> Result<Self, QaError> {
        let holder_name = format!("account_api_holder_{}", &random_uuid()[..8]);
        let claims = json!({ "sub": admin, "role": "authenticated", "aal": "aal1" }).to_string();
        let stmt = format!(
            "begin;set local application_name={};
    set local idle_in_transaction_session_timeout='15s';set local role authenticated;
    set local request.jwt.claims={};
    select public.set_account_api_access({},{},{});",
            q(&holder_name),
            q(&claims),
            q(manager),
            text_array(&[READ_SCOPE]),
            text_array(&[READ_SCOPE, WRITE_SCOPE]),
        );

        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            timeout(
                Duration::from_millis(7000),
                conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(stmt))),
            )
            .await
            .map_err(|_| QaError::new("Holder timeout"))??;
            let (release_tx, release_rx) = oneshot::channel::<bool>();
            let (done_tx, done_rx) = oneshot::channel::<Result<(), QaError>>();
            tokio::spawn(async move {
                let commit = release_rx.await.unwrap_or(false);
                let tail = if commit { "commit;" } else { "rollback;" };
                let res = conn.execute(tail).await.map(|_| ()).map_err(QaError::from);
                let _ = conn.close().await;
                let _ = done_tx.send(res);
            });
            return Ok(Self {
                holder_name,
                backend: Some(HeldScopeBackend::Sqlx {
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
            .ok_or_else(|| QaError::new("Failed to open holder stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| QaError::new("Failed to open holder stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| QaError::new("Failed to open holder stderr"))?;

        let stderr_task = tokio::spawn(collect_utf8(stderr));
        let mut lines = BufReader::new(stdout).lines();

        let payload = format!("{stmt}\n\\echo NARROWED\n");
        stdin.write_all(payload.as_bytes()).await?;
        stdin.flush().await?;

        let wait_marker = async {
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) if line.contains("NARROWED") => return Ok(()),
                    Ok(Some(_)) => {}
                    Ok(None) => return Err(QaError::new("holder psql closed before NARROWED")),
                    Err(e) => return Err(QaError::from(e)),
                }
            }
        };

        let mut held = Self {
            holder_name,
            backend: Some(HeldScopeBackend::Docker {
                child: Box::new(child),
                stdin: Some(stdin),
                stderr_task,
            }),
        };

        if let Err(err) = timeout(Duration::from_millis(7000), wait_marker)
            .await
            .map_err(|_| {
                QaError::new(
                    "The uncommitted scope update must finish before the concurrent token call",
                )
            })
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
            HeldScopeBackend::Sqlx {
                release_tx,
                done_rx,
            } => {
                let _ = release_tx.send(commit);
                done_rx
                    .await
                    .map_err(|_| QaError::new("holder task dropped"))??;
                Ok(())
            }
            HeldScopeBackend::Docker {
                mut child,
                stdin,
                stderr_task,
            } => {
                if let Some(mut s) = stdin {
                    let tail = if commit {
                        "commit;\n\\q\n"
                    } else {
                        "rollback;\n\\q\n"
                    };
                    let _ = s.write_all(tail.as_bytes()).await;
                    let _ = s.shutdown().await;
                }
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                if commit && status.code() != Some(0) {
                    return Err(QaError::new(format!(
                        "holder psql exited {:?}: {err_text}",
                        status.code()
                    )));
                }
                Ok(())
            }
        }
    }
}

impl Drop for HeldScopeTx {
    fn drop(&mut self) {
        if let Some(backend) = self.backend.take() {
            match backend {
                HeldScopeBackend::Sqlx { release_tx, .. } => {
                    let _ = release_tx.send(false);
                }
                HeldScopeBackend::Docker { mut child, .. } => {
                    let _ = child.start_kill();
                }
            }
        }
    }
}

#[tokio::test]
async fn db_account_api_tokens() {
    if !qa::require_portal_test_mode("db_account_api_tokens") {
        return;
    }

    with_default_test_database("account_api_tokens", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let template_id = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email_confirmed_at) values
      ({admin},clock_timestamp()),({manager},clock_timestamp()),({lecturer},clock_timestamp());
    insert into public.user_roles(user_id,role) values
      ({admin},'admin'),({manager},'management'),({lecturer},'lecturer');
    insert into public.course_templates(id,title) values ({template_id},'Fictional token template');",
            admin = q(&admin),
            manager = q(&manager),
            lecturer = q(&lecturer),
            template_id = q(&template_id),
        ))
        .await?;

        let human = |who: &str, expression: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!("select {expression}");
            async move { db.actor_json(&who, &expr).await }
        };
        let access = |user: &str, who: &str| {
            human(who, &format!("public.account_api_access({})", q(user)))
        };
        let set_scopes = |scopes: &[&str], previous: &[&str], user: &str, who: &str| {
            human(
                who,
                &format!(
                    "public.set_account_api_access({},{},{})",
                    q(user),
                    text_array(scopes),
                    text_array(previous),
                ),
            )
        };
        let issue = |scopes: &[&str], user: &str, days: i64| {
            human(
                &admin,
                &format!(
                    "public.issue_account_api_token({},'Fictional integration',{},{days})",
                    q(user),
                    text_array(scopes),
                ),
            )
        };
        let revoke = |id: &str, user: &str| {
            human(
                &admin,
                &format!("public.revoke_account_api_token({},{})", q(user), q(id)),
            )
        };
        let use_token = |token: &DecodedToken, operation: &str, payload: Value| {
            let db = db.clone();
            let cmd = token_command(token, operation, &payload);
            async move {
                db.sql_json(&format!(
                    "begin;set local role service_role;{cmd};commit;"
                ))
                .await
            }
        };
        let targets = |token: &DecodedToken, kind: &str| {
            use_token(
                token,
                "token_planning_targets",
                json!({ "p_kind": kind, "p_query": "Fictional token", "p_limit": 2 }),
            )
        };
        let plan = |token: &DecodedToken, operations: Value, apply: bool, request: &str| {
            use_token(
                token,
                "token_planning_plan",
                json!({
                    "p_document": { "format": "luminovia.platform.plan", "version": 1, "operations": operations },
                    "p_request_id": request,
                    "p_apply": apply,
                }),
            )
        };
        let read_template = json!({
            "key": "read-template",
            "kind": "course_template",
            "action": "read",
            "id": template_id,
        });

        assert_eq!(
            access(&manager, &admin).await?,
            json!({ "eligible": true, "scopes": [], "tokens": [] })
        );
        let err = access(&manager, &manager)
            .await
            .expect_err("manager cannot inspect own access");
        assert!(err.matches("42501"), "{err}");
        let err = access(&manager, &lecturer)
            .await
            .expect_err("lecturer cannot inspect manager access");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(access(&lecturer, &admin).await?["eligible"], false);
        let err = set_scopes(&[READ_SCOPE], &[], &manager, &lecturer)
            .await
            .expect_err("lecturer cannot set scopes");
        assert!(err.matches("42501"), "{err}");
        let err = issue(&[READ_SCOPE], &manager, 30)
            .await
            .expect_err("cannot issue without granted scopes");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            set_scopes(&[WRITE_SCOPE, READ_SCOPE], &[], &manager, &admin).await?["scopes"],
            json!([READ_SCOPE, WRITE_SCOPE])
        );
        let err = set_scopes(&[READ_SCOPE], &[], &manager, &admin)
            .await
            .expect_err("stale previous scopes rejected");
        assert!(err.matches("40001"), "{err}");
        let err = set_scopes(&[READ_SCOPE, READ_SCOPE], &[READ_SCOPE, WRITE_SCOPE], &manager, &admin)
            .await
            .expect_err("duplicate scopes rejected");
        assert!(err.matches("22023"), "{err}");
        for days in [0_i64, 91] {
            let err = issue(&[READ_SCOPE], &manager, days)
                .await
                .expect_err("out-of-range expiry rejected");
            assert!(err.matches("22023"), "{err}");
        }
        println!(
            "PASS API access is off by default and only an authenticated Admin can grant current eligible staff scoped access"
        );

        let issued_read = issue(&[READ_SCOPE], &manager, 30).await?;
        let read_token = decode_token(&issued_read)?;
        let write_token = decode_token(&issue(&[WRITE_SCOPE], &manager, 30).await?)?;
        let both_token = decode_token(&issue(&[READ_SCOPE, WRITE_SCOPE], &manager, 30).await?)?;
        let overview = access(&manager, &admin).await?;
        assert_eq!(overview["tokens"].as_array().map(Vec::len), Some(3));
        let mut token_keys: Vec<String> = overview["tokens"][0]
            .as_object()
            .ok_or_else(|| QaError::new("overview.tokens[0] must be object"))?
            .keys()
            .cloned()
            .collect();
        token_keys.sort();
        assert_eq!(
            token_keys,
            vec![
                "created_at",
                "expires_at",
                "id",
                "label",
                "last_used_at",
                "revoked_at",
                "scopes",
            ]
        );
        assert!(!overview.to_string().contains(&read_token.secret));
        assert_eq!(
            db.sql(&format!(
                "select encode(secret_hash,'hex') from private.account_api_tokens where id={}",
                q(&read_token.id)
            ))
            .await?,
            read_token.hash
        );
        assert_eq!(
            db.sql(&format!(
                "select details::text ilike '%' || {} || '%' from public.audit_events where resource_id={}",
                q(&read_token.secret),
                q(&read_token.id),
            ))
            .await?,
            "f"
        );
        for role in ["anon", "authenticated", "service_role"] {
            assert_eq!(
                db.sql(&format!(
                    "select has_table_privilege({}, 'private.account_api_tokens', 'SELECT')",
                    q(role)
                ))
                .await?,
                "f"
            );
            assert_eq!(
                db.sql(&format!(
                    "select has_function_privilege({}, 'public.use_account_api_token(uuid,text,text,jsonb)', 'EXECUTE')",
                    q(role)
                ))
                .await?,
                if role == "service_role" { "t" } else { "f" }
            );
        }
        let err = db
            .actor(
                &manager,
                &token_command(
                    &read_token,
                    "token_planning_targets",
                    &json!({ "p_kind": "course_template" }),
                ),
            )
            .await
            .expect_err("authenticated role cannot execute use_account_api_token");
        assert!(err.matches("42501"), "{err}");
        let bad_hash_token = DecodedToken {
            hash: "0".repeat(64),
            ..read_token.clone()
        };
        assert_eq!(
            targets(&bad_hash_token, "course_template").await?,
            json!({ "error": "PT401" })
        );
        let ov_after = access(&manager, &admin).await?;
        let found_read = ov_after["tokens"]
            .as_array()
            .and_then(|ts| ts.iter().find(|t| t["id"] == read_token.id))
            .ok_or_else(|| QaError::new("readToken missing"))?;
        assert!(found_read["last_used_at"].is_null());
        println!(
            "PASS Token secrets appear once, hashes stay private, and only the service dispatcher can use them"
        );

        let directory = targets(&read_token, "course_template").await?;
        assert_eq!(
            directory["items"],
            json!([{ "id": template_id, "label": "Fictional token template" }])
        );
        assert_eq!(
            targets(&write_token, "course_template").await?,
            json!({ "error": "PT403" })
        );
        let snapshot = plan(&read_token, json!([read_template]), false, &random_uuid()).await?;
        assert_eq!(
            snapshot["results"][0]["values"]["title"],
            "Fictional token template"
        );
        assert_eq!(snapshot["results"][0]["values"]["archived"], false);
        assert!(
            !snapshot["results"][0]["editable"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|v| v == "archived"))
        );

        let update = json!({
            "key": "update-template",
            "kind": "course_template",
            "action": "update",
            "id": template_id,
            "revision": snapshot["results"][0]["revision"],
            "values": { "title": "Fictional token template revised" },
        });
        assert_eq!(
            plan(&write_token, json!([read_template]), false, &random_uuid()).await?,
            json!({ "error": "PT403" })
        );
        assert_eq!(
            plan(&read_token, json!([update]), false, &random_uuid()).await?,
            json!({ "error": "PT403" })
        );
        assert_eq!(
            plan(
                &write_token,
                json!([read_template, update]),
                false,
                &random_uuid()
            )
            .await?,
            json!({ "error": "PT403" })
        );
        let mut op_company = update.clone();
        op_company["kind"] = json!("company");
        assert_eq!(
            plan(&both_token, json!([op_company]), true, &random_uuid()).await?,
            json!({ "error": "PT403" })
        );
        let mut op_delete = read_template.clone();
        op_delete["action"] = json!("delete");
        assert_eq!(
            plan(&both_token, json!([op_delete]), true, &random_uuid()).await?,
            json!({ "error": "PT403" })
        );
        let mut op_archive = update.clone();
        op_archive["values"] = json!({ "archived": true });
        assert_eq!(
            plan(&both_token, json!([op_archive]), true, &random_uuid()).await?,
            json!({ "error": "PT403" })
        );
        let mut op_job_pub = update.clone();
        op_job_pub["kind"] = json!("job");
        op_job_pub["values"] = json!({ "status": "published" });
        assert_eq!(
            plan(&both_token, json!([op_job_pub]), false, &random_uuid()).await?,
            json!({ "error": "PT403" })
        );
        let mut op_ref = update.clone();
        op_ref["values"] = json!({ "$ref": read_template["key"] });
        assert_eq!(
            plan(&both_token, json!([read_template, op_ref]), false, &random_uuid()).await?,
            json!({ "error": "22023" })
        );
        let mut op_offer = update.clone();
        op_offer["kind"] = json!("job");
        op_offer["revision"] = json!("1");
        op_offer["values"] = json!({ "offer": { "status": "published" } });
        assert_eq!(
            plan(&both_token, json!([op_offer]), false, &random_uuid()).await?,
            json!({ "error": "22023" })
        );
        assert_eq!(
            use_token(&both_token, "issue_account_api_token", json!({})).await?,
            json!({ "error": "PT403" })
        );
        assert_eq!(
            plan(&write_token, json!([update]), false, &random_uuid()).await?["applied"],
            false
        );
        assert_eq!(
            plan(&read_token, json!([read_template]), false, &random_uuid()).await?["results"][0]
                ["values"]["title"],
            "Fictional token template"
        );

        let request = random_uuid();
        let committed = plan(&both_token, json!([update]), true, &request).await?;
        assert_eq!(committed["applied"], true);
        assert_eq!(
            plan(&both_token, json!([update]), true, &request).await?,
            committed
        );
        assert_eq!(
            plan(&both_token, json!([update]), true, &random_uuid()).await?,
            json!({ "error": "PT409" })
        );
        assert_eq!(
            plan(&read_token, json!([read_template]), false, &random_uuid()).await?["results"][0]
                ["values"]["title"],
            "Fictional token template revised"
        );
        let ov_used = access(&manager, &admin).await?;
        let found_used = ov_used["tokens"]
            .as_array()
            .and_then(|ts| ts.iter().find(|t| t["id"] == read_token.id))
            .ok_or_else(|| QaError::new("readToken missing"))?;
        assert!(
            found_used["last_used_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "expected last_used_at to be populated, got {found_used}"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where actor_id={} and resource_id={} and action='catalogue.json.saved'",
                q(&manager),
                q(&template_id),
            ))
            .await?,
            "1"
        );

        // The token still has its planning scopes while this specific native course
        // permission is gone. Keeping jobs.manage must not widen course access.
        db.sql("delete from public.role_permissions where role='management' and permission='courses.manage'")
            .await?;
        assert_eq!(access(&manager, &admin).await?["eligible"], true);
        assert_eq!(
            targets(&read_token, "course_template").await?["items"],
            json!([])
        );
        assert_eq!(
            plan(&read_token, json!([read_template]), false, &random_uuid()).await?,
            json!({ "error": "42501" })
        );
        assert_eq!(
            plan(&both_token, json!([update]), true, &request).await?,
            json!({ "error": "42501" })
        );
        db.sql("insert into public.role_permissions(role,permission) values('management','courses.manage')")
            .await?;
        println!(
            "PASS Independent read and write scopes preserve allowlisted native targets, revisions, previews, receipts and audit actors"
        );

        let sentinel = json!({ "role": "service_role", "sub": lecturer, "route": "sentinel" });
        for kind in ["course_template", "lecturer"] {
            let cmd = token_command(
                &read_token,
                "token_planning_targets",
                &json!({ "p_kind": kind }),
            );
            let out = db
                .sql(&format!(
                    "begin;set local role service_role;
      set local request.jwt.claims={};
      set local request.jwt.claim.sub={};
      set local request.jwt.claim.role='service_role';
      {cmd};
      select (auth.jwt()->>'route'='sentinel' and auth.uid()={}
        and current_setting('request.jwt.claim.role')='service_role');
      commit;",
                    q(&sentinel.to_string()),
                    q(&lecturer),
                    q(&lecturer),
                ))
                .await?;
            assert_eq!(out.lines().last(), Some("t"));
        }
        db.sql(&format!(
            "update private.account_api_tokens set window_requests=59,window_started_at=clock_timestamp() where id={}",
            q(&read_token.id)
        ))
        .await?;
        assert_eq!(
            targets(&read_token, "lecturer").await?,
            json!({ "error": "PT403" })
        );
        assert_eq!(
            targets(&read_token, "course_template").await?,
            json!({ "error": "PT429" })
        );
        db.sql(&format!(
            "update private.account_api_tokens set window_started_at=clock_timestamp()-interval '61 seconds' where id={}",
            q(&read_token.id)
        ))
        .await?;
        assert_eq!(
            targets(&read_token, "course_template").await?["items"][0]["id"],
            template_id
        );
        println!(
            "PASS Caller identity is transaction-local and failed valid-key calls count toward the bounded rate limit"
        );

        let err = revoke(&both_token.id, &admin)
            .await
            .expect_err("cannot revoke token for wrong user");
        assert!(err.matches("42501"), "{err}");

        // Hold a real uncommitted scope change until the machine request is observed
        // waiting on that account. The result must reflect the winning revocation.
        let mut holder = HeldScopeTx::start(&db, &admin, &manager).await?;
        let waiter_name = format!("account_api_waiter_{}", &random_uuid()[..8]);
        let waiting_sql = format!(
            "begin;set local application_name={};
      set local statement_timeout='10s';set local role service_role;
      {};commit;",
            q(&waiter_name),
            token_command(
                &both_token,
                "token_planning_plan",
                &json!({
                    "p_document": { "format": "luminovia.platform.plan", "version": 1, "operations": [update] },
                    "p_request_id": request,
                    "p_apply": true,
                }),
            ),
        );
        let db_wait = db.clone();
        let waiting = tokio::spawn(async move { db_wait.sql_json(&waiting_sql).await });

        let mut blocked = false;
        let deadline = Instant::now() + Duration::from_millis(5000);
        while !blocked && Instant::now() < deadline {
            blocked = db
                .sql(&format!(
                    "select exists(select 1 from pg_stat_activity waiter join pg_stat_activity holder
        on holder.pid=any(pg_blocking_pids(waiter.pid)) where waiter.application_name={}
        and holder.application_name={})",
                    q(&waiter_name),
                    q(&holder.holder_name),
                ))
                .await?
                == "t";
            if !blocked {
                sleep(Duration::from_millis(20)).await;
            }
        }
        if !blocked {
            let _ = holder.finish(false).await;
            let _ = waiting.await;
            panic!("The token call must wait on the scope change transaction");
        }
        holder.finish(true).await?;
        let waiting_res = waiting
            .await
            .map_err(|e| QaError::new(format!("waiting task panicked: {e}")))??;
        assert_eq!(waiting_res, json!({ "error": "PT401" }));

        assert_eq!(
            targets(&both_token, "course_template").await?,
            json!({ "error": "PT401" })
        );
        assert_eq!(
            targets(&write_token, "course_template").await?,
            json!({ "error": "PT401" })
        );
        set_scopes(&[READ_SCOPE, WRITE_SCOPE], &[READ_SCOPE], &manager, &admin).await?;
        assert_eq!(
            targets(&both_token, "course_template").await?,
            json!({ "error": "PT401" })
        );
        let expiry_test = decode_token(&issue(&[READ_SCOPE], &manager, 30).await?)?;
        db.sql(&format!(
            "update private.account_api_tokens set expires_at=clock_timestamp()-interval '1 second' where id={}",
            q(&expiry_test.id)
        ))
        .await?;
        assert_eq!(
            targets(&expiry_test, "course_template").await?,
            json!({ "error": "PT401" })
        );
        db.sql(&format!(
            "update auth.users set email_confirmed_at=null where id={}",
            q(&manager)
        ))
        .await?;
        assert_eq!(access(&manager, &admin).await?["eligible"], false);
        let err = issue(&[READ_SCOPE], &manager, 30)
            .await
            .expect_err("unconfirmed email cannot get token");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            targets(&read_token, "course_template").await?,
            json!({ "error": "PT401" })
        );
        db.sql(&format!(
            "update auth.users set email_confirmed_at=clock_timestamp() where id={}",
            q(&manager)
        ))
        .await?;
        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&manager)
        ))
        .await?;
        assert_eq!(
            targets(&read_token, "course_template").await?,
            json!({ "error": "PT401" })
        );
        assert_eq!(access(&manager, &admin).await?["eligible"], false);
        db.sql(&format!(
            "update public.profiles set active=true where id={m};
    delete from public.user_roles where user_id={m} and role='management'",
            m = q(&manager)
        ))
        .await?;
        assert_eq!(
            targets(&read_token, "course_template").await?,
            json!({ "error": "PT401" })
        );
        let err = issue(&[READ_SCOPE], &manager, 30)
            .await
            .expect_err("user without management role cannot get token");
        assert!(err.matches("42501"), "{err}");
        let revoked = revoke(&read_token.id, &manager).await?;
        assert!(
            revoked["revoked_at"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "expected revoked_at to be set, got {revoked}"
        );
        assert_eq!(revoke(&read_token.id, &manager).await?, revoked);
        set_scopes(&[], &[READ_SCOPE, WRITE_SCOPE], &manager, &admin).await?;
        println!(
            "PASS Scope removal permanently revokes affected tokens; live expiry, email confirmation, suspension and role removal deny existing credentials"
        );

        set_scopes(&[READ_SCOPE], &[], &admin, &admin).await?;
        let admin_token = decode_token(&issue(&[READ_SCOPE], &admin, 30).await?)?;
        assert_eq!(
            targets(&admin_token, "course_template").await?["items"][0]["id"],
            template_id
        );
        // The machine request must never acquire or simulate the administrator's MFA session.
        db.sql("update private.privileged_authenticator_policy set mode='required' where singleton")
            .await?;
        assert_eq!(
            targets(&admin_token, "course_template").await?,
            json!({ "error": "PT401" })
        );
        let err = access(&admin, &admin)
            .await
            .expect_err("enforcing privileged MFA blocks access check");
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS Enforcing privileged MFA blocks administration without proof and blocks old machine tokens for that identity"
        );
        Ok(())
    })
    .await
    .expect("db_account_api_tokens failed");
}
