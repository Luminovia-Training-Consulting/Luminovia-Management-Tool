//! Ported from `scripts/chat-room-unread-db-tests.mjs`.
//! Real actor-scoped unread state and read/mark race on an isolated PostgreSQL database.

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, postgres::PgConnectOptions};
use std::future::Future;
use std::process::Stdio;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::time::{sleep, timeout};

async fn call(db: &TestDatabase, who: &str, name: &str, args: &str) -> Result<String, QaError> {
    db.actor(who, &format!("select public.{name}({args})"))
        .await
}

async fn rows(db: &TestDatabase, who: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .actor_json(
            who,
            "select coalesce(json_agg(x),'[]') from public.chat_rooms_with_manual_unread() x",
        )
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("Expected JSON array from chat_rooms_with_manual_unread()"))
}

async fn run_lock_holder<F, Fut>(
    db: &Arc<TestDatabase>,
    lock_sql: &str,
    commit_sql: &str,
    while_locked: F,
) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    let db_url = std::env::var("PORTAL_TEST_DATABASE_URL")
        .ok()
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .filter(|s| !s.trim().is_empty());

    if let Some(url) = db_url {
        let opts = PgConnectOptions::from_str(&url)?.database(db.database());
        let mut conn = PgConnection::connect_with(&opts).await?;
        let begin_res: Result<(), QaError> = async {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!("begin;{lock_sql}")))
                .execute(&mut conn)
                .await?;
            Ok(())
        }
        .await;
        if let Err(err) = begin_res {
            let _ = sqlx::raw_sql("rollback").execute(&mut conn).await;
            let _ = conn.close().await;
            return Err(err);
        }
        let inner_res = while_locked().await;
        if inner_res.is_err() {
            let _ = sqlx::raw_sql("rollback").execute(&mut conn).await;
            let _ = conn.close().await;
            return inner_res;
        }
        let commit_res = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("{commit_sql}commit;")))
            .execute(&mut conn)
            .await;
        let _ = conn.close().await;
        commit_res?;
        return Ok(());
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
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Failed to open holder stderr"))?;

    let stderr_task = tokio::spawn(async move {
        let mut buf = String::new();
        let _ = stderr.read_to_string(&mut buf).await;
        buf
    });
    let mut lines = BufReader::new(stdout).lines();

    stdin
        .write_all(format!("begin;{lock_sql}select 'READY';\n").as_bytes())
        .await?;
    stdin.flush().await?;

    let ready = timeout(Duration::from_secs(15), async {
        loop {
            match lines.next_line().await? {
                Some(line) if line.contains("READY") => return Ok::<bool, QaError>(true),
                Some(_) => {}
                None => return Ok(false),
            }
        }
    })
    .await
    .map_err(|_| QaError::new("Timed out waiting for holder READY"))??;
    if !ready {
        drop(stdin);
        let _ = child.wait().await;
        let err = stderr_task.await.unwrap_or_default();
        return Err(QaError::new(format!("Holder exited before READY: {err}")));
    }

    let inner_res = while_locked().await;
    if let Err(err) = inner_res {
        let _ = stdin.write_all(b"rollback;\\q\n").await;
        let _ = stdin.shutdown().await;
        let _ = child.wait().await;
        let _ = stderr_task.await;
        return Err(err);
    }

    stdin
        .write_all(format!("{commit_sql}commit;\\q\n").as_bytes())
        .await?;
    stdin.shutdown().await?;

    let drain = tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
    let status = child.wait().await?;
    let _ = drain.await;
    let err_text = stderr_task.await.unwrap_or_default();
    if !status.success() {
        return Err(QaError::new(err_text));
    }
    Ok(())
}

#[tokio::test]
async fn db_chat_room_unread() {
    if !crate::qa::require_portal_test_mode("db_chat_room_unread") {
        return;
    }

    with_default_test_database("chat_room_unread", |db| async move {
        let a = random_uuid();
        let b = random_uuid();
        let outsider = random_uuid();

        let users_sql = [&a, &b, &outsider]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email)
             values {users_sql};
            insert into public.user_roles(user_id, role)
            values ({}, 'lecturer'),
                   ({}, 'lecturer'),
                   ({}, 'lecturer');",
            q(&a),
            q(&b),
            q(&outsider),
        ))
        .await?;

        let room = db
            .actor(
                &b,
                &format!(
                    "select public.create_chat_group('Fictional topic',array[{}::uuid],'topic',null)",
                    q(&a),
                ),
            )
            .await?;

        async fn check<F, Fut>(checks: &mut usize, name: &str, f: F) -> Result<(), QaError>
        where
            F: FnOnce() -> Fut,
            Fut: Future<Output = Result<(), QaError>>,
        {
            f().await?;
            *checks += 1;
            println!("PASS {name}");
            Ok(())
        }

        let mut checks: usize = 0;

        check(
            &mut checks,
            "Only own membership is marked, without changing the read cursor or another actor",
            || async {
                let before = db
                    .sql(&format!(
                        "select last_read_at || ':' || last_read_message_id
                 from public.chat_members
                 where room_id = {}
                   and user_id = {}",
                        q(&room),
                        q(&a),
                    ))
                    .await?;
                call(&db, &a, "mark_chat_unread", &q(&room)).await?;
                let a_rows = rows(&db, &a).await?;
                assert_eq!(a_rows[0]["manual_unread"], true);
                assert_eq!(a_rows[0]["unread_count"], 0);
                let b_rows = rows(&db, &b).await?;
                assert_eq!(b_rows[0]["manual_unread"], false);
                assert_eq!(
                    db.sql(&format!(
                        "select last_read_at || ':' || last_read_message_id
                     from public.chat_members
                     where room_id = {}
                       and user_id = {}",
                        q(&room),
                        q(&a),
                    ))
                    .await?,
                    before
                );
                let err = call(&db, &outsider, "mark_chat_unread", &q(&room))
                    .await
                    .expect_err("expected denied");
                assert!(err.matches("denied"), "expected denied, got {err}");
                let err = db
                    .sql(&format!(
                        "set role anon;select public.mark_chat_unread({})",
                        q(&room),
                    ))
                    .await
                    .expect_err("expected permission denied");
                assert!(
                    err.matches("permission denied"),
                    "expected permission denied, got {err}"
                );
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "Mute-only preserves the manual marker; explicit read clears it even in an empty room",
            || async {
                call(&db, &a, "mark_chat_read", &format!("{},null,true", q(&room))).await?;
                assert_eq!(rows(&db, &a).await?[0]["manual_unread"], true);
                call(&db, &a, "mark_chat_read", &format!("{},null,null", q(&room))).await?;
                assert_eq!(rows(&db, &a).await?[0]["manual_unread"], false);
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "Clearing a previously empty room never acknowledges a message that arrived after its empty page",
            || async {
                call(&db, &a, "mark_chat_unread", &q(&room)).await?;
                let before = db
                    .sql(&format!(
                        "select last_read_at || ':' || last_read_message_id
                 from public.chat_members
                 where room_id = {}
                   and user_id = {}",
                        q(&room),
                        q(&a),
                    ))
                    .await?;
                call(
                    &db,
                    &b,
                    "send_message",
                    &format!(
                        "{},'Fictional message arrived after empty page',{},null",
                        q(&room),
                        q(&random_uuid()),
                    ),
                )
                .await?;
                assert_eq!(rows(&db, &a).await?[0]["unread_count"], 1);
                call(&db, &a, "clear_chat_manual_unread", &q(&room)).await?;
                let after_rows = rows(&db, &a).await?;
                assert_eq!(after_rows[0]["manual_unread"], false);
                assert_eq!(after_rows[0]["unread_count"], 1);
                assert_eq!(
                    db.sql(&format!(
                        "select last_read_at || ':' || last_read_message_id
                     from public.chat_members
                     where room_id = {}
                       and user_id = {}",
                        q(&room),
                        q(&a),
                    ))
                    .await?,
                    before
                );
                call(&db, &a, "mark_chat_read", &format!("{},null,null", q(&room))).await?;
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "Actual unread counts remain accurate independently of the manual flag",
            || async {
                call(
                    &db,
                    &b,
                    "send_message",
                    &format!("{},'Fictional first',{},null", q(&room), q(&random_uuid())),
                )
                .await?;
                assert_eq!(rows(&db, &a).await?[0]["unread_count"], 1);
                call(&db, &a, "mark_chat_unread", &q(&room)).await?;
                let marked = rows(&db, &a).await?;
                assert_eq!(marked[0]["unread_count"], 1);
                assert_eq!(marked[0]["manual_unread"], true);
                call(&db, &a, "mark_chat_read", &format!("{},null,null", q(&room))).await?;
                let cleared = rows(&db, &a).await?;
                assert_eq!(cleared[0]["unread_count"], 0);
                assert_eq!(cleared[0]["manual_unread"], false);
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "A read or empty-room clear already waiting cannot erase a later committed unread mark",
            || async {
                for method in ["mark_chat_read", "clear_chat_manual_unread"] {
                    let tag = format!("unread_reader_{}", random_uuid().replace('-', ""));
                    let claims = json!({
                        "sub": a,
                        "aal": "aal1",
                        "role": "authenticated",
                    })
                    .to_string();
                    let lock_sql = format!(
                        "select 1 from public.chat_members where room_id={} and user_id={} for update;",
                        q(&room),
                        q(&a),
                    );
                    let commit_sql = format!(
                        "set local role authenticated;set local request.jwt.claims={};select public.mark_chat_unread({});",
                        q(&claims),
                        q(&room),
                    );

                    let db_holder = Arc::clone(&db);
                    let db_bg = Arc::clone(&db);
                    let db_poll = Arc::clone(&db);
                    let a_reader = a.clone();
                    let room_reader = room.clone();
                    let tag_reader = tag.clone();
                    let reader_handle = Arc::new(tokio::sync::Mutex::new(None));
                    let reader_handle_inner = Arc::clone(&reader_handle);

                    run_lock_holder(&db_holder, &lock_sql, &commit_sql, move || async move {
                        let a_bg = a_reader.clone();
                        let room_bg = room_reader.clone();
                        let tag_bg = tag_reader.clone();
                        let suffix = if method == "mark_chat_read" {
                            ",null,null"
                        } else {
                            ""
                        };
                        let handle = tokio::spawn(async move {
                            db_bg
                                .actor(
                                    &a_bg,
                                    &format!(
                                        "set local application_name={};select public.{method}({}{suffix})",
                                        q(&tag_bg),
                                        q(&room_bg),
                                    ),
                                )
                                .await
                        });
                        *reader_handle_inner.lock().await = Some(handle);

                        let wait_by = Instant::now() + Duration::from_secs(15);
                        let mut locked = false;
                        while Instant::now() < wait_by {
                            locked = db_poll
                                .sql(&format!(
                                    "select exists(select 1 from pg_stat_activity where datname = current_database() and application_name = {} and wait_event_type = 'Lock')",
                                    q(&tag_reader),
                                ))
                                .await?
                                == "t";
                            if locked {
                                break;
                            }
                            sleep(Duration::from_millis(20)).await;
                        }
                        assert!(
                            locked,
                            "The prior {method} statement is genuinely blocked on the membership row"
                        );
                        Ok(())
                    })
                    .await?;

                    let handle = reader_handle
                        .lock()
                        .await
                        .take()
                        .ok_or_else(|| QaError::new("Missing reader task handle"))?;
                    handle
                        .await
                        .map_err(|e| QaError::new(format!("reader task panicked: {e}")))??;
                    assert_eq!(rows(&db, &a).await?[0]["manual_unread"], true);
                    call(&db, &a, "mark_chat_read", &format!("{},null,null", q(&room))).await?;
                    assert_eq!(rows(&db, &a).await?[0]["manual_unread"], false);
                }
                Ok(())
            },
        )
        .await?;

        check(
            &mut checks,
            "Revoked members immediately lose the list and both mutations",
            || async {
                call(
                    &db,
                    &b,
                    "manage_chat_member",
                    &format!("{},{},true", q(&room), q(&a)),
                )
                .await?;
                assert_eq!(rows(&db, &a).await?, Vec::<Value>::new());
                let err = call(&db, &a, "mark_chat_unread", &q(&room))
                    .await
                    .expect_err("expected denied");
                assert!(err.matches("denied"), "expected denied, got {err}");
                let err = call(&db, &a, "mark_chat_read", &format!("{},null,null", q(&room)))
                    .await
                    .expect_err("expected denied");
                assert!(err.matches("denied"), "expected denied, got {err}");
                Ok(())
            },
        )
        .await?;

        println!("{checks} chat room unread SQL groups passed");
        Ok(())
    })
    .await
    .expect("db_chat_room_unread failed");
}
