//! Ported from `scripts/enquiries-db-tests.mjs`.
//! Real isolated PostgreSQL intake, permissions, idempotency and conversion.

use std::future::Future;
use std::process::Stdio;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, postgres::PgConnectOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::qa;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::{assert_lms_response, validate_schema};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{QaError, collect_utf8, random_uuid};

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

struct HoldGate {
    backend: Option<HoldBackend>,
    released: bool,
}

impl HoldGate {
    async fn open(db: &TestDatabase, text: &str) -> Result<Self, QaError> {
        let marker = format!("enquiry_gate_{}", random_uuid().replace('-', ""));
        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            let stmt = format!(
                "begin;set local application_name={};{};select {};",
                q(&marker),
                text,
                q(&marker),
            );
            run_sqlx_simple(&mut conn, &stmt).await?;
            return Ok(Self {
                backend: Some(HoldBackend::Sqlx { conn }),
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
            .ok_or_else(|| QaError::new("Failed to open enquiry lock stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| QaError::new("Failed to open enquiry lock stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| QaError::new("Failed to open enquiry lock stderr"))?;

        let stderr_task = tokio::spawn(collect_utf8(stderr));
        let mut reader = BufReader::new(stdout).lines();

        stdin
            .write_all(
                format!(
                    "begin;set local application_name={};{};select {};\n",
                    q(&marker),
                    text,
                    q(&marker),
                )
                .as_bytes(),
            )
            .await?;
        stdin.flush().await?;

        let wait_ready = async {
            loop {
                match reader.next_line().await {
                    Ok(Some(line)) if line.contains(&marker) => return Ok(()),
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        return Err(QaError::new(
                            "Owned enquiry lock transaction exited before readiness",
                        ));
                    }
                    Err(err) => return Err(QaError::from(err)),
                }
            }
        };

        if let Err(err) = timeout(Duration::from_secs(10), wait_ready)
            .await
            .map_err(|_| QaError::new("Owned enquiry lock transaction did not become ready"))
            .and_then(|r| r)
        {
            drop(stdin);
            let _ = child.kill().await;
            let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
            let msg = if err_text.trim().is_empty() {
                err.message
            } else {
                err_text
            };
            return Err(QaError::new(msg));
        }

        Ok(Self {
            backend: Some(HoldBackend::Docker {
                child: Box::new(child),
                stdin,
                stderr_task,
            }),
            released: false,
        })
    }

    async fn finish(&mut self, before_commit: &str) -> Result<(), QaError> {
        if self.released {
            return Ok(());
        }
        self.released = true;
        let Some(backend) = self.backend.take() else {
            return Ok(());
        };
        match backend {
            HoldBackend::Sqlx { mut conn } => {
                let res = run_sqlx_simple(&mut conn, &format!("{before_commit}\ncommit;")).await;
                let _ = conn.close().await;
                res
            }
            HoldBackend::Docker {
                mut child,
                mut stdin,
                stderr_task,
            } => {
                stdin
                    .write_all(format!("{before_commit}\ncommit;\n\\q\n").as_bytes())
                    .await?;
                stdin.shutdown().await?;
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                if !status.success() {
                    let msg = if err_text.trim().is_empty() {
                        "Owned enquiry lock transaction failed".to_owned()
                    } else {
                        err_text
                    };
                    return Err(QaError::new(msg));
                }
                Ok(())
            }
        }
    }
}

async fn run_sqlx_simple(conn: &mut PgConnection, sql: &str) -> Result<(), QaError> {
    let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned())).fetch_many(conn);
    while let Some(item) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        let _ = item?;
    }
    Ok(())
}

async fn wait_blocked(db: &TestDatabase, identifier: &str) -> Result<(), QaError> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let query = format!(
        "select exists(select 1 from pg_stat_activity where datname = current_database() and pid <> pg_backend_pid() and (application_name = {} or position({} in query) > 0) and cardinality(pg_blocking_pids(pid)) > 0)",
        q(identifier),
        q(identifier),
    );
    while Instant::now() < deadline {
        if db.sql(&query).await? == "t" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err(QaError::new(
        "Expected owned enquiry statement never reached a proven lock wait",
    ))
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

fn contains_ci_pair(err: &QaError, first: &str, second: &str) -> bool {
    let lower = err.to_string().to_ascii_lowercase();
    if let Some(pos) = lower.find(first) {
        lower[pos + first.len()..].contains(second)
    } else {
        false
    }
}

async fn receive(
    db: &TestDatabase,
    body: &Value,
    key: &str,
    hash: &str,
) -> Result<String, QaError> {
    let body_json = serde_json::to_string(body)?;
    db.sql(&format!(
        "begin;set local role service_role;select public.receive_website_enquiry({},'{}',{}::jsonb);commit;",
        q(hash),
        key,
        q(&body_json),
    ))
    .await
}

async fn projection(db: &TestDatabase, name: &str, raw: String) -> Result<Value, QaError> {
    let _ = db;
    let body: Value = serde_json::from_str(&raw)?;
    assert_lms_response(name, &body)?;
    Ok(body)
}

async fn detail(db: &TestDatabase, who: &str, id: &str, aal: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, aal, &format!("select public.enquiry_detail('{id}')"))
        .await?;
    projection(db, "enquiry_detail", raw).await
}

async fn manage(
    db: &TestDatabase,
    who: &str,
    id: &str,
    action: &str,
    body: &Value,
    version: i64,
    key: &str,
) -> Result<String, QaError> {
    let body_json = serde_json::to_string(body)?;
    let result = db
        .actor_with_aal(
            who,
            "aal1",
            &format!(
                "select public.manage_enquiry('{id}',{},{}::jsonb,{version},'{key}')",
                q(action),
                q(&body_json),
            ),
        )
        .await?;
    assert_lms_response("manage_enquiry", &Value::String(result.clone()))?;
    Ok(result)
}

#[tokio::test]
async fn db_enquiries() {
    if !qa::require_portal_test_mode("db_enquiries") {
        return;
    }

    with_default_test_database("enquiries_test", |db: Arc<TestDatabase>| async move {
        let manager = random_uuid();
        let admin = random_uuid();
        let lecturer = random_uuid();
        let client = random_uuid();

        let users_sql = [&manager, &admin, &lecturer, &client]
            .iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
         values {users_sql};
        insert into public.user_roles
        values ('{manager}', 'management'),
               ('{admin}', 'admin'),
               ('{lecturer}', 'lecturer'),
               ('{client}', 'client')"
        ))
        .await?;

        let payload = json!({
            "company_name": "Fictional Training Company",
            "contact_name": "Fictional Contact",
            "email": "contact@example.invalid",
            "phone": "",
            "topic": "Fictional network course",
            "message": "Please review this fictional enquiry. <script>literal</script>",
            "preferred_dates": "Next month",
            "duration": "2 days",
            "delivery_type": "online",
            "time_zone": "Europe/Berlin",
            "locale": "en",
            "privacy_notice_version": "fictional-v1",
            "consent": true,
        });

        let sender = "a".repeat(64);
        let other_sender = "b".repeat(64);
        let submission = random_uuid();

        let mut checks = 0usize;
        let mut id = String::new();

        check(
            "Only the server integration role can receive enquiries; anonymous/authenticated direct writes deny",
            &mut checks,
            || async {
                let body_json = serde_json::to_string(&payload)?;
                for role in ["anon", "authenticated"] {
                    let err = db
                        .sql(&format!(
                            "begin;set local role {role};select public.receive_website_enquiry('{sender}','{submission}',{});commit;",
                            q(&body_json),
                        ))
                        .await
                        .expect_err("expected permission denied");
                    assert!(err.matches("permission denied"), "{err}");
                }
                let err = db
                    .actor(&lecturer, "select * from private.website_enquiries")
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "Simultaneous exact retries create one request, one receipt history and one notification per manager",
            &mut checks,
            || async {
                let (r1, r2, r3) = tokio::join!(
                    receive(&db, &payload, &submission, &sender),
                    receive(&db, &payload, &submission, &sender),
                    receive(&db, &payload, &submission, &sender),
                );
                let v1 = r1?;
                let v2 = r2?;
                let v3 = r3?;
                assert_eq!(v1, v2);
                assert_eq!(v2, v3);
                id = v1;
                assert_eq!(
                    db.sql("select count(*) from private.website_enquiries").await?,
                    "1"
                );
                assert_eq!(
                    db.sql("select count(*) from private.website_enquiry_events").await?,
                    "1"
                );
                assert_eq!(
                    db.sql(&format!(
                        "
                select count(*) from private.administration_activity
                where action = 'enquiry.received' and actor_id is null
                  and resource_id = '{id}'
            "
                    ))
                    .await?,
                    "1",
                    "One intake receipt without sender data or fabricated actor"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)
                     from public.notifications
                     where resource_id = '{id}'"
                    ))
                    .await?,
                    "2"
                );
                let mut changed = payload.clone();
                changed["message"] = json!("Changed retry");
                let err = receive(&db, &changed, &submission, &sender)
                    .await
                    .expect_err("expected retry conflict");
                assert!(err.matches("retry conflict"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "Accepted owner-only resolver and enquiry helper deny direct calls while the own inbox resolves enquiry links",
            &mut checks,
            || async {
                for role in ["anon", "authenticated", "service_role"] {
                    for name in ["notification_target", "enquiry_notification_target"] {
                        let err = db
                            .sql(&format!(
                                "begin;set local role {role};select private.{name}('website_enquiry','{id}');commit;"
                            ))
                            .await
                            .expect_err("expected permission denied");
                        assert!(err.matches("permission denied"), "{err}");
                    }
                }
                let inbox = db
                    .actor_json(&manager, "select public.notification_inbox()")
                    .await?;
                let notice = inbox["items"]
                    .as_array()
                    .expect("inbox items")
                    .iter()
                    .find(|item| item["kind"] == "website_enquiry")
                    .expect("Committed enquiry notification is present in the manager's own inbox");
                assert_eq!(notice["href"], format!("/enquiries/{id}"));
                assert_eq!(notice["title"], "");
                let denied = db
                    .actor_json(&lecturer, "select public.notification_inbox()")
                    .await?;
                assert!(
                    !denied["items"]
                        .as_array()
                        .expect("denied items")
                        .iter()
                        .any(|item| item["kind"] == "website_enquiry")
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Validation rejects unknown identity fields, malformed contacts, missing consent and invalid time zones",
            &mut checks,
            || async {
                let mut with_role = payload.clone();
                with_role["role"] = json!("admin");
                let mut no_consent = payload.clone();
                no_consent["consent"] = json!(false);
                let mut empty_company = payload.clone();
                empty_company["company_name"] = json!("");
                let mut newline_email = payload.clone();
                newline_email["email"] = json!("x\n@bad.invalid");
                let mut quote_email = payload.clone();
                quote_email["email"] = json!("bad\"@example.invalid");
                let mut double_dot_email = payload.clone();
                double_dot_email["email"] = json!("first..last@example.invalid");
                let mut leading_dot_email = payload.clone();
                leading_dot_email["email"] = json!(".first@example.invalid");
                let mut bad_tz = payload.clone();
                bad_tz["time_zone"] = json!("not-a-zone");
                let mut array_message = payload.clone();
                array_message["message"] = json!([]);

                for body in [
                    with_role,
                    no_consent,
                    empty_company,
                    newline_email,
                    quote_email,
                    double_dot_email,
                    leading_dot_email,
                    bad_tz,
                    array_message,
                ] {
                    let err = receive(&db, &body, &random_uuid(), &sender)
                        .await
                        .expect_err("expected Invalid website enquiry");
                    assert!(err.matches("Invalid website enquiry"), "{err}");
                }
                Ok(())
            },
        )
        .await?;

        check(
            "Every acknowledged conventional email remains readable by the frontend consumer schema",
            &mut checks,
            || async {
                let z_email_schema = json!({
                    "$schema": "https://json-schema.org/draft/2020-12/schema",
                    "type": "string",
                    "format": "email",
                    "pattern": "^(?:[A-Za-z0-9_'+\\-]+\\.)*[A-Za-z0-9_'+\\-]*[A-Za-z0-9_+-]@(?:[A-Za-z0-9][A-Za-z0-9\\-]*\\.)+[A-Za-z]{2,}$",
                });
                let c_sender = "c".repeat(64);
                for email in [
                    "first.last+training@example.invalid",
                    "o'brien@example.invalid",
                    "member_name-2@example.invalid",
                    "CAPITAL@EXAMPLE.INVALID",
                ] {
                    let mut body = payload.clone();
                    body["email"] = json!(email);
                    body["company_name"] = json!("Fictional Email Consumer Company");
                    let current = receive(&db, &body, &random_uuid(), &c_sender).await?;
                    let received = detail(&db, &manager, &current, "aal1").await?;
                    validate_schema(&z_email_schema, &received["payload"]["email"])
                        .unwrap_or_else(|e| panic!("z.email() failed for {email}: {e}"));
                }
                Ok(())
            },
        )
        .await?;

        check(
            "Read/search/triage require current management capability and permission; clients cannot query internal intake",
            &mut checks,
            || async {
                for who in [&lecturer, &client] {
                    let err = detail(&db, who, &id, "aal1")
                        .await
                        .expect_err("expected management required");
                    assert!(contains_ci_pair(&err, "management", "required"), "{err}");
                    let err = db
                        .actor(who, "select public.enquiry_inbox()")
                        .await
                        .expect_err("expected management required");
                    assert!(contains_ci_pair(&err, "management", "required"), "{err}");
                }
                assert_eq!(
                    detail(&db, &manager, &id, "aal1").await?["payload"]["message"],
                    payload["message"]
                );
                let context = projection(
                    &db,
                    "enquiry_context",
                    db.actor(&manager, "select public.enquiry_context()").await?,
                )
                .await?;
                assert_eq!(context["can_convert"], true);
                assert!(
                    context["staff"]
                        .as_array()
                        .expect("staff array")
                        .iter()
                        .any(|item| item["id"] == manager)
                );
                let page = projection(
                    &db,
                    "enquiry_inbox",
                    db.actor(
                        &manager,
                        "select public.enquiry_inbox('Fictional Training Company')",
                    )
                    .await?,
                )
                .await?;
                let paged = projection(
                    &db,
                    "enquiry_inbox",
                    db.actor(&manager, "select public.enquiry_inbox('', '', null, null, 1)")
                        .await?,
                )
                .await?;
                assert_eq!(paged["has_more"], true);
                assert_eq!(paged["items"][0]["id"], paged["next_cursor"]["id"]);
                assert_eq!(page["items"][0]["id"], id);
                assert!(!page.to_string().contains(payload["email"].as_str().unwrap()));
                Ok(())
            },
        )
        .await?;

        check(
            "Sender-scoped persisted limits survive retries and do not trust submitted network headers",
            &mut checks,
            || async {
                for index in 1..10 {
                    let mut body = payload.clone();
                    body["topic"] = json!(format!("Fictional {index}"));
                    receive(&db, &body, &random_uuid(), &sender).await?;
                }
                let mut overflow = payload.clone();
                overflow["topic"] = json!("Overflow");
                let err = receive(&db, &overflow, &random_uuid(), &sender)
                    .await
                    .expect_err("expected rate limit");
                assert!(err.matches("rate limit"), "{err}");
                assert_eq!(
                    receive(&db, &payload, &submission, &sender).await?,
                    id,
                    "Exact retries do not consume another rate slot"
                );
                let mut indep = payload.clone();
                indep["topic"] = json!("Independent integration sender");
                let other_id = receive(&db, &indep, &random_uuid(), &other_sender).await?;
                assert!(!other_id.is_empty());
                Ok(())
            },
        )
        .await?;

        check(
            "Management can create one explicit customer/contact without replacing original enquiry input",
            &mut checks,
            || async {
                let key = random_uuid();
                let empty = json!({});
                manage(&db, &manager, &id, "create_customer", &empty, 1, &key).await?;
                manage(&db, &manager, &id, "create_customer", &empty, 1, &key).await?;
                let enquiry = detail(&db, &manager, &id, "aal1").await?;
                let org_id = enquiry["organisation_id"]
                    .as_str()
                    .expect("organisation_id present");
                assert!(!org_id.is_empty());
                assert_eq!(enquiry["payload"], payload);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)
                     from public.organisation_contacts
                     where organisation_id = '{org_id}'"
                    ))
                    .await?,
                    "1"
                );
                let err = manage(
                    &db,
                    &manager,
                    &id,
                    "create_customer",
                    &empty,
                    2,
                    &random_uuid(),
                )
                .await
                .expect_err("expected already linked");
                assert!(err.matches("already linked"), "{err}");
                let err = manage(
                    &db,
                    &manager,
                    &id,
                    "assign",
                    &json!({ "user_id": lecturer }),
                    2,
                    &random_uuid(),
                )
                .await
                .expect_err("expected assignee unavailable");
                assert!(err.matches("assignee unavailable"), "{err}");
                manage(
                    &db,
                    &manager,
                    &id,
                    "assign",
                    &json!({ "user_id": admin }),
                    2,
                    &random_uuid(),
                )
                .await?;
                manage(
                    &db,
                    &manager,
                    &id,
                    "status",
                    &json!({ "status": "reviewing", "reason": "Fictional triage accepted" }),
                    3,
                    &random_uuid(),
                )
                .await?;
                Ok(())
            },
        )
        .await?;

        let now = now_ms();
        let starts = format_utc_millis(now + 60 * 86_400_000)?;
        let ends = format_utc_millis(now + 60 * 86_400_000 + 3_600_000)?;
        let conversion = json!({
            "template_id": "",
            "time_zone": "Europe/Berlin",
            "delivery_type": "online",
            "venue": "",
            "draft": { "title": "Reviewed course title", "description": "Reviewed course outline" },
            "sessions": [{ "starts_at": starts, "ends_at": ends }],
        });

        check(
            "Failed conversion is transactional and cannot leave a template, run or changed enquiry",
            &mut checks,
            || async {
                let templates = db
                    .sql("select count(*) from public.course_templates")
                    .await?;
                let runs = db.sql("select count(*) from public.course_runs").await?;
                let mut overlapping = conversion.clone();
                overlapping["sessions"] = json!([
                    { "starts_at": starts, "ends_at": ends },
                    { "starts_at": starts, "ends_at": ends },
                ]);
                let err = manage(
                    &db,
                    &manager,
                    &id,
                    "convert",
                    &overlapping,
                    4,
                    &random_uuid(),
                )
                .await
                .expect_err("expected overlapping");
                assert!(err.matches("overlapping"), "{err}");
                assert_eq!(
                    db.sql("select count(*) from public.course_templates")
                        .await?,
                    templates
                );
                assert_eq!(db.sql("select count(*) from public.course_runs").await?, runs);

                let mut bad_draft = conversion.clone();
                bad_draft["draft"]["contact"] = payload["email"].clone();
                let err = manage(
                    &db,
                    &manager,
                    &id,
                    "convert",
                    &bad_draft,
                    4,
                    &random_uuid(),
                )
                .await
                .expect_err("expected Invalid enquiry draft fields");
                assert!(err.matches("Invalid enquiry draft fields"), "{err}");
                assert_eq!(detail(&db, &manager, &id, "aal1").await?["version"], 4);
                Ok(())
            },
        )
        .await?;

        check(
            "Concurrent conversions produce one complete existing course run and reject the stale approver",
            &mut checks,
            || async {
                let first_key = random_uuid();
                let second_key = random_uuid();
                let (r1, r2) = tokio::join!(
                    manage(&db, &manager, &id, "convert", &conversion, 4, &first_key),
                    manage(&db, &admin, &id, "convert", &conversion, 4, &second_key),
                );
                let results = [r1, r2];
                assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
                let rejected_matches = results
                    .iter()
                    .filter(|r| match r {
                        Err(err) => {
                            let s = err.to_string();
                            s.find("PT409")
                                .is_some_and(|p| s[p + 5..].contains("Enquiry changed"))
                        }
                        Ok(_) => false,
                    })
                    .count();
                assert_eq!(rejected_matches, 1);

                let enquiry = detail(&db, &manager, &id, "aal1").await?;
                assert_eq!(enquiry["status"], "converted");
                let run_id = enquiry["course_run_id"]
                    .as_str()
                    .expect("course_run_id present");
                assert!(!run_id.is_empty());
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)
                     from public.course_sessions
                     where course_run_id = '{run_id}'"
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select published
                     from public.course_runs
                     where id = '{run_id}'"
                    ))
                    .await?,
                    "f"
                );
                assert_eq!(enquiry["payload"], payload);
                assert_eq!(
                    db.sql_json(&format!(
                        "select jsonb_build_object(
                  'title', template.title, 'description', template.description,
                  'owner', template.owner_organisation_id)
                  from public.course_runs run join public.course_templates template on run.template_id=template.id
                  where run.id='{run_id}'"
                    ))
                    .await?,
                    json!({
                        "title": conversion["draft"]["title"],
                        "description": conversion["draft"]["description"],
                        "owner": enquiry["organisation_id"],
                    })
                );
                assert_eq!(receive(&db, &payload, &submission, &sender).await?, id);
                assert_eq!(
                    db.sql("select count(*) from private.client_course_requests")
                        .await?,
                    "0",
                    "No invented commercial quote or accepted client request"
                );
                let err = manage(
                    &db,
                    &manager,
                    &id,
                    "link_customer",
                    &json!({ "organisation_id": enquiry["organisation_id"] }),
                    5,
                    &random_uuid(),
                )
                .await
                .expect_err("expected preserved");
                assert!(err.matches("preserved"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "The recoverable creator converts exactly the reviewed enquiry and preserves additional reviewed content",
            &mut checks,
            || async {
                let mut rec_payload = payload.clone();
                rec_payload["topic"] = json!("Fictional recoverable training");
                let rec_sender = random_uuid().replace('-', "").repeat(2);
                let source = receive(&db, &rec_payload, &random_uuid(), &rec_sender).await?;
                manage(
                    &db,
                    &manager,
                    &source,
                    "create_customer",
                    &json!({}),
                    1,
                    &random_uuid(),
                )
                .await?;
                let replacement = random_uuid();
                let change = |who: String, action: &'static str, draft_id: String, revision: i64, body: Value| {
                    let db = db.clone();
                    async move {
                        let body_json = serde_json::to_string(&body)?;
                        db.actor_json(
                            &who,
                            &format!(
                                "select public.course_creator_draft_action({},'{}',{revision},{}::jsonb)",
                                q(action),
                                draft_id,
                                q(&body_json),
                            ),
                        )
                        .await
                    }
                };
                let start = |who: String, draft: String, version: i64| {
                    change(
                        who,
                        "start_enquiry",
                        draft,
                        0,
                        json!({ "enquiry_id": source, "version": version }),
                    )
                };

                // Separate editor tabs submit independent IDs, but must resume the
                // same draft for the same manager and enquiry revision.
                let (d0, d1, d2, d3, d4) = tokio::join!(
                    start(manager.clone(), random_uuid(), 2),
                    start(manager.clone(), random_uuid(), 2),
                    start(manager.clone(), random_uuid(), 2),
                    start(manager.clone(), random_uuid(), 2),
                    start(manager.clone(), random_uuid(), 2),
                );
                let opened_drafts = [d0?, d1?, d2?, d3?, d4?];
                let first = &opened_drafts[0];
                let first_id = first["id"].as_str().expect("first draft id").to_owned();
                let opened_ids: Vec<&str> = opened_drafts
                    .iter()
                    .map(|d| d["id"].as_str().expect("id"))
                    .collect();
                assert_eq!(opened_ids, vec![first_id.as_str(); 5]);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.course_creator_drafts
          where enquiry_id={} and owner_id={} and enquiry_version=2",
                        q(&source),
                        q(&manager),
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(first["from_enquiry"], true);
                assert_eq!(
                    first["payload"]["run"]["organisation_id"],
                    detail(&db, &manager, &source, "aal1").await?["organisation_id"]
                );
                assert_eq!(
                    first["payload"]["content"]["title"],
                    "Fictional recoverable training"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select course_run_id is null from private.website_enquiries where id='{source}'"
                    ))
                    .await?,
                    "t"
                );
                assert_eq!(
                    start(manager.clone(), random_uuid(), 2).await?["id"],
                    first_id
                );

                let err = start(lecturer.clone(), random_uuid(), 2)
                    .await
                    .expect_err("expected 42501|privilege");
                assert!(
                    err.matches("42501") || err.to_string().to_ascii_lowercase().contains("privilege"),
                    "{err}"
                );
                let err = change(
                    admin.clone(),
                    "save",
                    first_id.clone(),
                    1,
                    first["payload"].clone(),
                )
                .await
                .expect_err("expected 42501|privilege");
                assert!(
                    err.matches("42501") || err.to_string().to_ascii_lowercase().contains("privilege"),
                    "{err}"
                );
                let err = change(
                    manager.clone(),
                    "duplicate",
                    first_id.clone(),
                    1,
                    json!({ "new_id": random_uuid() }),
                )
                .await
                .expect_err("expected 42501|privilege");
                assert!(
                    err.matches("42501") || err.to_string().to_ascii_lowercase().contains("privilege"),
                    "{err}"
                );

                manage(
                    &db,
                    &manager,
                    &source,
                    "note",
                    &json!({ "note": "Fictional source revision changed" }),
                    2,
                    &random_uuid(),
                )
                .await?;
                let organisation = first["payload"]["run"]["organisation_id"]
                    .as_str()
                    .expect("organisation_id");
                let preset_input = json!({
                    "name": "Fictional enquiry delivery",
                    "archived": false,
                    "config": {
                        "time_zone": "Europe/Berlin",
                        "starts_at": "08:00",
                        "ends_at": "15:00",
                        "contact_id": Value::Null,
                        "delivery": {
                            "mode": "online",
                            "venue_id": Value::Null,
                            "meeting_platform": "teams",
                            "teaching_instructions": "Review the meeting link before the start.",
                        },
                    },
                });
                let preset_json = serde_json::to_string(&preset_input)?;
                let preset = db
                    .actor_json(
                        &manager,
                        &format!(
                            "select public.save_training_operational_preset({},null,0,{}::jsonb)",
                            q(organisation),
                            q(&preset_json),
                        ),
                    )
                    .await?;
                let plan = |draft: &Value| {
                    json!({
                        "run": {
                            "template_id": "",
                            "organisation_id": draft["payload"]["run"]["organisation_id"],
                            "time_zone": "Europe/Berlin",
                            "delivery_type": "online",
                            "teaching_language": "en",
                            "venue": "",
                            "operational_preset": {
                                "id": preset["id"],
                                "revision": preset["revision"],
                                "apply_delivery": true,
                            },
                            "sessions": [{ "starts_at": starts, "ends_at": ends }],
                        },
                        "content": {
                            "title": "Reviewed course",
                            "description": "Reviewed public outline",
                            "syllabus": "Reviewed syllabus",
                            "prerequisites": "Reviewed prerequisite",
                            "topic_ids": [],
                        },
                        "next_action": "offer",
                    })
                };

                let err = change(
                    manager.clone(),
                    "create_course",
                    first_id.clone(),
                    1,
                    plan(first),
                )
                .await
                .expect_err("expected PT409|Enquiry changed");
                assert!(
                    err.matches("PT409") || err.matches("Enquiry changed"),
                    "{err}"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select course_run_id is null from private.website_enquiries where id='{source}'"
                    ))
                    .await?,
                    "t"
                );
                let resumed = start(manager.clone(), replacement.clone(), 3).await?;
                let mut bad_org_plan = plan(&resumed);
                bad_org_plan["run"]["organisation_id"] = json!(random_uuid());
                let err = change(
                    manager.clone(),
                    "create_course",
                    replacement.clone(),
                    1,
                    bad_org_plan,
                )
                .await
                .expect_err("expected 22023|invalid_parameter_value");
                assert!(
                    err.matches("22023")
                        || err
                            .to_string()
                            .to_ascii_lowercase()
                            .contains("invalid_parameter_value"),
                    "{err}"
                );
                let same_command = plan(&resumed);
                let (rec_res, rep_res) = tokio::join!(
                    change(
                        manager.clone(),
                        "create_course",
                        replacement.clone(),
                        1,
                        same_command.clone(),
                    ),
                    change(
                        manager.clone(),
                        "create_course",
                        replacement.clone(),
                        1,
                        same_command,
                    ),
                );
                let receipt = rec_res?;
                let replay = rep_res?;
                assert_eq!(receipt, replay);
                assert_eq!(receipt["next_action"], "offer");
                let converted = detail(&db, &manager, &source, "aal1").await?;
                assert_eq!(converted["course_run_id"], receipt["course_run_id"]);
                assert_eq!(converted["payload"]["message"], payload["message"]);
                let receipt_run_id = receipt["course_run_id"].as_str().expect("course_run_id");
                assert_eq!(
                    db.sql(&format!(
                        "select template.syllabus || '/' || template.prerequisites || '/' || run.teaching_language from public.course_runs run
          join public.course_templates template on template.id=run.template_id
          where run.id='{receipt_run_id}'"
                    ))
                    .await?,
                    "Reviewed syllabus/Reviewed prerequisite/en"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select defaults->>'teaching_instructions' from private.training_course_delivery
          where course_run_id='{receipt_run_id}'"
                    ))
                    .await?,
                    preset_input["config"]["delivery"]["teaching_instructions"]
                        .as_str()
                        .unwrap()
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Reasoned closure/reopening and append-only notes retain full management history",
            &mut checks,
            || async {
                let mut follow_up = payload.clone();
                follow_up["topic"] = json!("Fictional follow-up");
                let second = receive(&db, &follow_up, &random_uuid(), &other_sender).await?;
                manage(
                    &db,
                    &manager,
                    &second,
                    "status",
                    &json!({ "status": "closed", "reason": "Fictional duplicate reviewed" }),
                    1,
                    &random_uuid(),
                )
                .await?;
                manage(
                    &db,
                    &manager,
                    &second,
                    "status",
                    &json!({ "status": "reviewing", "reason": "Fictional reopening requested" }),
                    2,
                    &random_uuid(),
                )
                .await?;
                manage(
                    &db,
                    &manager,
                    &second,
                    "note",
                    &json!({ "note": "Fictional clarification captured." }),
                    3,
                    &random_uuid(),
                )
                .await?;
                let enquiry = detail(&db, &admin, &second, "aal1").await?;
                assert_eq!(
                    enquiry["history"].as_array().expect("history").len(),
                    4
                );
                assert_eq!(
                    enquiry["history"][3]["reason"],
                    "Fictional clarification captured."
                );
                let err = db
                    .actor(
                        &manager,
                        "update private.website_enquiry_events set reason='overwrite'",
                    )
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "An enquiry decision holding authority serializes a concurrent role/activity revocation before its commit",
            &mut checks,
            || async {
                let request = random_uuid();
                let revoke_tag = format!("enquiry_revoke_{}", random_uuid());
                let mut auth_payload = payload.clone();
                auth_payload["topic"] = json!("Fictional authority lock order");
                let current = receive(&db, &auth_payload, &random_uuid(), &other_sender).await?;
                let mut gate = HoldGate::open(
                    &db,
                    &format!(
                        "select id
                 from private.website_enquiries
                 where id = '{current}' for update"
                    ),
                )
                .await?;

                let res: Result<(), QaError> = async {
                    let db_mut = db.clone();
                    let manager_mut = manager.clone();
                    let current_mut = current.clone();
                    let request_mut = request.clone();
                    let mutation = tokio::spawn(async move {
                        manage(
                            &db_mut,
                            &manager_mut,
                            &current_mut,
                            "note",
                            &json!({ "note": "Authorised before revocation commits" }),
                            1,
                            &request_mut,
                        )
                        .await
                    });
                    wait_blocked(&db, &request).await?;

                    let db_rev = db.clone();
                    let manager_rev = manager.clone();
                    let revoke_tag_sql = revoke_tag.clone();
                    let revoked = tokio::spawn(async move {
                        db_rev
                            .sql(&format!(
                                "begin;set local application_name={};delete from public.user_roles where user_id='{manager_rev}';update public.profiles set active=false where id='{manager_rev}';commit;",
                                q(&revoke_tag_sql),
                            ))
                            .await
                    });
                    wait_blocked(&db, &revoke_tag).await?;
                    gate.finish("").await?;
                    let (m_res, r_res) = tokio::join!(mutation, revoked);
                    m_res.map_err(|e| QaError::new(e.to_string()))??;
                    r_res.map_err(|e| QaError::new(e.to_string()))??;

                    assert_eq!(
                        db.sql(&format!(
                            "select version
                         from private.website_enquiries
                         where id = '{current}'"
                        ))
                        .await?,
                        "2"
                    );
                    let err = manage(
                        &db,
                        &manager,
                        &current,
                        "note",
                        &json!({ "note": "Authorised before revocation commits" }),
                        1,
                        &request,
                    )
                    .await
                    .expect_err("expected management required");
                    assert!(contains_ci_pair(&err, "management", "required"), "{err}");
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)
                         from private.website_enquiry_events
                         where enquiry_id = '{current}' and action ='note'"
                        ))
                        .await?,
                        "1"
                    );
                    Ok(())
                }
                .await;
                let finish_res = gate.finish("").await;
                res?;
                finish_res?;

                db.sql(&format!(
                    "update public.profiles
                 set active= true
                 where id = '{manager}';
                insert into public.user_roles
                values ('{manager}', 'management')"
                ))
                .await?;
                Ok(())
            },
        )
        .await?;

        check(
            "A revocation holding the profile first denies a blocked mutation without an event, receipt or version increment",
            &mut checks,
            || async {
                let request = random_uuid();
                let mut rev_payload = payload.clone();
                rev_payload["topic"] = json!("Fictional revocation wins");
                let current = receive(&db, &rev_payload, &random_uuid(), &other_sender).await?;
                let mut gate = HoldGate::open(
                    &db,
                    &format!(
                        "select id
                 from public.profiles
                 where id = '{manager}' for update"
                    ),
                )
                .await?;

                let res: Result<(), QaError> = async {
                    let db_den = db.clone();
                    let manager_den = manager.clone();
                    let current_den = current.clone();
                    let request_den = request.clone();
                    let denied = tokio::spawn(async move {
                        manage(
                            &db_den,
                            &manager_den,
                            &current_den,
                            "note",
                            &json!({ "note": "Must never be committed" }),
                            1,
                            &request_den,
                        )
                        .await
                    });
                    wait_blocked(&db, &request).await?;
                    gate.finish(&format!(
                        "delete
                     from public.user_roles
                     where user_id = '{manager}';
                    update public.profiles
                    set active= false
                    where id = '{manager}';"
                    ))
                    .await?;
                    let err = denied
                        .await
                        .map_err(|e| QaError::new(e.to_string()))?
                        .expect_err("expected management required");
                    assert!(contains_ci_pair(&err, "management", "required"), "{err}");

                    assert_eq!(
                        db.sql(&format!(
                            "select version
                         from private.website_enquiries
                         where id = '{current}'"
                        ))
                        .await?,
                        "1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)
                         from private.website_enquiry_events
                         where enquiry_id = '{current}' and action ='note'"
                        ))
                        .await?,
                        "0"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)
                         from private.website_enquiry_requests
                         where request_id = '{request}'"
                        ))
                        .await?,
                        "0"
                    );
                    Ok(())
                }
                .await;
                let finish_res = gate.finish("").await;
                res?;
                finish_res?;

                db.sql(&format!(
                    "update public.profiles
                 set active= true
                 where id = '{manager}';
                insert into public.user_roles
                values ('{manager}', 'management')"
                ))
                .await?;
                Ok(())
            },
        )
        .await?;

        check(
            "A capability change committed during an enquiry-row wait is rechecked before any mutation",
            &mut checks,
            || async {
                let request = random_uuid();
                let mut post_payload = payload.clone();
                post_payload["topic"] = json!("Fictional post-wait authority");
                let current = receive(&db, &post_payload, &random_uuid(), &other_sender).await?;
                let mut gate = HoldGate::open(
                    &db,
                    &format!(
                        "select id
                 from private.website_enquiries
                 where id = '{current}' for update"
                    ),
                )
                .await?;

                let res: Result<(), QaError> = async {
                    let db_den = db.clone();
                    let manager_den = manager.clone();
                    let current_den = current.clone();
                    let request_den = request.clone();
                    let denied = tokio::spawn(async move {
                        manage(
                            &db_den,
                            &manager_den,
                            &current_den,
                            "note",
                            &json!({ "note": "Must not pass a stale capability check" }),
                            1,
                            &request_den,
                        )
                        .await
                    });
                    wait_blocked(&db, &request).await?;
                    db.sql(
                        "delete from public.role_permissions where role='management' and permission='organisations.manage'",
                    )
                    .await?;
                    gate.finish("").await?;
                    let err = denied
                        .await
                        .map_err(|e| QaError::new(e.to_string()))?
                        .expect_err("expected management required");
                    assert!(contains_ci_pair(&err, "management", "required"), "{err}");

                    assert_eq!(
                        db.sql(&format!(
                            "select version
                         from private.website_enquiries
                         where id = '{current}'"
                        ))
                        .await?,
                        "1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)
                         from private.website_enquiry_requests
                         where request_id = '{request}'"
                        ))
                        .await?,
                        "0"
                    );
                    Ok(())
                }
                .await;
                let finish_res = gate.finish("").await;
                let restore_res = db
                    .sql("insert into public.role_permissions values('management','organisations.manage') on conflict do nothing")
                    .await;
                res?;
                finish_res?;
                restore_res?;
                Ok(())
            },
        )
        .await?;

        check(
            "A conversion receipt cannot be reused after its separate course capability is revoked",
            &mut checks,
            || async {
                let mut conv_payload = payload.clone();
                conv_payload["topic"] = json!("Fictional conversion receipt authority");
                let current = receive(&db, &conv_payload, &random_uuid(), &other_sender).await?;
                let organisation = detail(&db, &manager, &id, "aal1").await?["organisation_id"]
                    .clone();
                manage(
                    &db,
                    &manager,
                    &current,
                    "link_customer",
                    &json!({ "organisation_id": organisation }),
                    1,
                    &random_uuid(),
                )
                .await?;
                let request = random_uuid();
                manage(
                    &db,
                    &manager,
                    &current,
                    "convert",
                    &conversion,
                    2,
                    &request
                )
                .await?;
                db.sql(
                    "delete from public.role_permissions where role='management' and permission='courses.manage'",
                )
                .await?;
                let restricted = projection(
                    &db,
                    "enquiry_context",
                    db.actor(&manager, "select public.enquiry_context()").await?,
                )
                .await?;
                assert_eq!(restricted["can_convert"], false);
                assert_eq!(restricted["templates"], json!([]));
                assert_eq!(
                    detail(&db, &manager, &current, "aal1").await?["course_run_id"],
                    Value::Null
                );
                let err = manage(
                    &db,
                    &manager,
                    &current,
                    "convert",
                    &conversion,
                    2,
                    &request
                )
                .await
                .expect_err("expected Course management required");
                assert!(
                    contains_ci_pair(&err, "course management", "required"),
                    "{err}"
                );
                db.sql("insert into public.role_permissions values('management','courses.manage')")
                    .await?;
                Ok(())
            },
        )
        .await?;

        check(
            "Current permission revocation and suspension deny retained-token enquiry reads and mutations",
            &mut checks,
            || async {
                db.sql(&format!(
                    "delete
                       from public.user_roles
                       where user_id = '{manager}'"
                ))
                .await?;
                let err = detail(&db, &manager, &id, "aal1")
                    .await
                    .expect_err("expected management required");
                assert!(contains_ci_pair(&err, "management", "required"), "{err}");
                let err = manage(
                    &db,
                    &manager,
                    &id,
                    "note",
                    &json!({ "note": "Denied" }),
                    5,
                    &random_uuid(),
                )
                .await
                .expect_err("expected management required");
                assert!(contains_ci_pair(&err, "management", "required"), "{err}");
                db.sql(&format!(
                    "update public.profiles
                       set active= false
                       where id = '{admin}'"
                ))
                .await?;
                let err = detail(&db, &admin, &id, "aal1")
                    .await
                    .expect_err("expected management required");
                assert!(contains_ci_pair(&err, "management", "required"), "{err}");
                for table in [
                    "website_enquiries",
                    "website_enquiry_events",
                    "website_enquiry_requests",
                ] {
                    assert_eq!(
                        db.sql(&format!(
                            "select relrowsecurity
                         from pg_class
                         where oid = 'private.{table}'::regclass"
                        ))
                        .await?,
                        "t"
                    );
                }
                Ok(())
            },
        )
        .await?;

        check(
            "Strict PL/pgSQL diagnostics include every new implementation with no warnings or errors",
            &mut checks,
            || async {
                db.sql("create extension plpgsql_check with schema extensions")
                    .await?;
                let functions = db
                    .sql_json(
                        "select jsonb_agg(p.oid::regprocedure::text order by p.proname) from pg_proc p join pg_namespace n on n.oid=p.pronamespace where n.nspname='private' and p.proname in ('receive_website_enquiry','enquiry_context','enquiry_inbox','enquiry_detail','manage_enquiry')",
                    )
                    .await?;
                let funcs = functions.as_array().expect("functions array");
                assert_eq!(funcs.len(), 5);
                for signature in funcs {
                    let sig = signature.as_str().expect("signature string");
                    let diagnostics = db
                        .sql_json(&format!(
                            "select coalesce(jsonb_agg(to_jsonb(t)), '[]'::jsonb)
                         from extensions.plpgsql_check_function_tb({}::regprocedure) t",
                            q(sig),
                        ))
                        .await?;
                    assert_eq!(
                        diagnostics,
                        json!([]),
                        "{sig}: {}",
                        serde_json::to_string(&diagnostics)?
                    );
                }
                Ok(())
            },
        )
        .await?;

        println!("\n{checks} website-enquiry PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_enquiries failed");
}
