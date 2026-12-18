//! Ported from `scripts/chat-topic-invitation-only-db-tests.mjs`.
//! Isolated PostgreSQL policy, creation, bypass and concurrency coverage for strict topic invitations.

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

async fn list_invitations(db: &TestDatabase, who: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .actor_json(
            who,
            "select coalesce(json_agg(x),'[]') from public.topic_invitation_inbox() x",
        )
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("Expected JSON array from topic_invitation_inbox()"))
}

fn matches_row_level(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("permission") {
        return true;
    }
    let bytes = lower.as_bytes();
    bytes
        .windows(9)
        .any(|w| w.starts_with(b"row") && w[3].is_ascii() && &w[4..] == b"level")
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
async fn db_chat_topic_invitation_only() {
    if !crate::qa::require_portal_test_mode("db_chat_topic_invitation_only") {
        return;
    }

    with_default_test_database("topic_invite_only", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let other = random_uuid();
        let outsider = random_uuid();

        let users_sql = [&owner, &peer, &other, &outsider]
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
                   ({}, 'lecturer'),
                   ({}, 'participant');",
            q(&owner),
            q(&peer),
            q(&other),
            q(&outsider),
        ))
        .await?;

        async fn run_check<F, Fut>(checks: &mut usize, name: &str, f: F) -> Result<(), QaError>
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

        let (strict, invitation) = {
            let strict_id = call(
                &db,
                &owner,
                "create_invitation_only_topic",
                &format!("{},array[{}]::uuid[]", q("Fictional strict"), q(&peer)),
            )
            .await?;
            assert_eq!(
                call(&db, &owner, "topic_invitation_only", &q(&strict_id)).await?,
                "t"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from public.chat_members
                     where room_id = {}
                       and user_id = {}
                       and removed_at is null",
                    q(&strict_id),
                    q(&peer),
                ))
                .await?,
                "0"
            );
            let inbox = list_invitations(&db, &peer).await?;
            let inv_id = inbox[0]["id"]
                .as_str()
                .ok_or_else(|| QaError::new("Missing invitation id"))?
                .to_owned();
            let err = call(
                &db,
                &owner,
                "create_invitation_only_topic",
                &format!(
                    "{},array[{},{}]::uuid[]",
                    q("Fictional invalid"),
                    q(&peer),
                    q(&outsider),
                ),
            )
            .await
            .expect_err("expected denied error");
            assert!(
                err.to_string().to_ascii_lowercase().contains("denied"),
                "expected denied error, got {err}"
            );
            assert_eq!(
                db.sql("select count(*) from public.chat_rooms where title='Fictional invalid'")
                    .await?,
                "0"
            );
            checks += 1;
            println!("PASS Strict group creation sends invitations atomically without adding invitees");
            (strict_id, inv_id)
        };

        run_check(
            &mut checks,
            "Direct add and forged direct table writes fail; consent is required and retry is idempotent",
            || async {
                let err = call(
                    &db,
                    &owner,
                    "manage_chat_member",
                    &format!("{},{},false", q(&strict), q(&peer)),
                )
                .await
                .expect_err("expected Invitation acceptance required");
                assert!(
                    err.matches("Invitation acceptance required"),
                    "expected Invitation acceptance required, got {err}"
                );
                let err = db
                    .actor(
                        &peer,
                        &format!(
                            "insert into public.chat_members(room_id, user_id)
                     values ({}, {})",
                            q(&strict),
                            q(&peer),
                        ),
                    )
                    .await
                    .expect_err("expected permission or row-level error");
                assert!(
                    matches_row_level(&err.to_string()),
                    "expected permission|row-level error, got {err}"
                );
                assert_eq!(
                    call(
                        &db,
                        &peer,
                        "respond_topic_invitation",
                        &format!("{},true", q(&invitation)),
                    )
                    .await?,
                    strict
                );
                assert_eq!(
                    call(
                        &db,
                        &peer,
                        "respond_topic_invitation",
                        &format!("{},true", q(&invitation)),
                    )
                    .await?,
                    strict
                );
                assert_eq!(
                    call(&db, &peer, "topic_invitation_only", &q(&strict)).await?,
                    "t"
                );
                call(
                    &db,
                    &owner,
                    "manage_chat_member",
                    &format!("{},{},true", q(&strict), q(&peer)),
                )
                .await?;
                let err = call(
                    &db,
                    &owner,
                    "manage_chat_member",
                    &format!("{},{},false", q(&strict), q(&peer)),
                )
                .await
                .expect_err("expected Invitation acceptance required");
                assert!(
                    err.matches("Invitation acceptance required"),
                    "expected Invitation acceptance required, got {err}"
                );
                let err = call(
                    &db,
                    &peer,
                    "respond_topic_invitation",
                    &format!("{},true", q(&invitation)),
                )
                .await
                .expect_err("expected unavailable error");
                assert!(
                    err.to_string().to_ascii_lowercase().contains("unavailable"),
                    "expected unavailable error, got {err}"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Only current owner changes mode and stale changes cannot silently overwrite it",
            || async {
                let room = call(
                    &db,
                    &owner,
                    "create_chat_group",
                    &format!("{},array[{}]::uuid[],'topic',null", q("Fictional ordinary"), q(&other)),
                )
                .await?;
                let err = call(
                    &db,
                    &other,
                    "set_topic_invitation_only",
                    &format!("{},false,true", q(&room)),
                )
                .await
                .expect_err("expected denied");
                assert!(err.to_string().to_ascii_lowercase().contains("denied"));
                let err = call(&db, &outsider, "topic_invitation_only", &q(&room))
                    .await
                    .expect_err("expected denied");
                assert!(err.to_string().to_ascii_lowercase().contains("denied"));
                assert_eq!(
                    call(
                        &db,
                        &owner,
                        "set_topic_invitation_only",
                        &format!("{},false,true", q(&room)),
                    )
                    .await?,
                    "t"
                );
                let err = call(
                    &db,
                    &owner,
                    "set_topic_invitation_only",
                    &format!("{},false,true", q(&room)),
                )
                .await
                .expect_err("expected changed");
                assert!(err.to_string().to_ascii_lowercase().contains("changed"));
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)
                     from public.chat_members
                     where room_id = {}
                       and user_id = {}
                       and removed_at is null",
                        q(&room),
                        q(&other),
                    ))
                    .await?,
                    "1"
                );
                let err = call(
                    &db,
                    &owner,
                    "manage_chat_member",
                    &format!("{},{},false", q(&room), q(&peer)),
                )
                .await
                .expect_err("expected Invitation acceptance required");
                assert!(err.matches("Invitation acceptance required"));
                assert_eq!(
                    call(
                        &db,
                        &owner,
                        "set_topic_invitation_only",
                        &format!("{},true,false", q(&room)),
                    )
                    .await?,
                    "f"
                );
                call(
                    &db,
                    &owner,
                    "manage_chat_member",
                    &format!("{},{},false", q(&room), q(&peer)),
                )
                .await?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)
                     from public.chat_members
                     where room_id = {}
                       and user_id = {}
                       and removed_at is null",
                        q(&room),
                        q(&peer),
                    ))
                    .await?,
                    "1"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Concurrent direct add rechecks the committed mode after the real room lock",
            || async {
                let room = call(
                    &db,
                    &owner,
                    "create_chat_group",
                    &format!("{},'{{}}'::uuid[],'topic',null", q("Fictional race")),
                )
                .await?;
                let tag = format!("strict_add_{}", random_uuid().replace('-', ""));
                let claims = json!({
                    "sub": owner,
                    "aal": "aal1",
                    "role": "authenticated",
                })
                .to_string();
                let lock_sql = format!(
                    "select id from public.chat_rooms where id={} for update;",
                    q(&room)
                );
                let commit_sql = format!(
                    "set local role authenticated;set local request.jwt.claims={};select public.set_topic_invitation_only({},false,true);",
                    q(&claims),
                    q(&room)
                );

                let db_holder = Arc::clone(&db);
                let db_bg = Arc::clone(&db);
                let db_poll = Arc::clone(&db);
                let owner_add = owner.clone();
                let peer_add = peer.clone();
                let room_add = room.clone();
                let tag_add = tag.clone();

                let add_handle = Arc::new(tokio::sync::Mutex::new(None));
                let add_handle_inner = Arc::clone(&add_handle);

                run_lock_holder(&db_holder, &lock_sql, &commit_sql, move || async move {
                    let room_bg = room_add.clone();
                    let peer_bg = peer_add.clone();
                    let tag_bg = tag_add.clone();
                    let owner_bg = owner_add.clone();
                    let handle = tokio::spawn(async move {
                        db_bg
                            .actor(
                                &owner_bg,
                                &format!(
                                    "set local application_name={};select public.manage_chat_member({},{},false)",
                                    q(&tag_bg),
                                    q(&room_bg),
                                    q(&peer_bg),
                                ),
                            )
                            .await
                    });
                    *add_handle_inner.lock().await = Some(handle);

                    let mut blocked = false;
                    let wait_by = Instant::now() + Duration::from_secs(15);
                    while Instant::now() < wait_by {
                        blocked = db_poll
                            .sql(&format!(
                                "select exists(select 1 from pg_stat_activity where datname = current_database() and application_name = {} and wait_event_type = 'Lock')",
                                q(&tag_add),
                            ))
                            .await?
                            == "t";
                        if blocked {
                            break;
                        }
                        sleep(Duration::from_millis(20)).await;
                    }
                    assert!(blocked, "expected concurrent manage_chat_member to block on lock");
                    Ok(())
                })
                .await?;

                let handle = add_handle
                    .lock()
                    .await
                    .take()
                    .ok_or_else(|| QaError::new("Missing add task handle"))?;
                let add_result = handle
                    .await
                    .map_err(|e| QaError::new(format!("add task panicked: {e}")))?;
                let err = add_result.expect_err("expected add to fail after strict mode commit");
                assert!(
                    err.matches("Invitation acceptance required"),
                    "expected Invitation acceptance required, got {err}"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)
                         from public.chat_members
                         where room_id = {}
                           and user_id = {}
                           and removed_at is null",
                        q(&room),
                        q(&peer),
                    ))
                    .await?,
                    "0"
                );
                Ok(())
            },
        )
        .await?;

        println!("{checks} invitation-only SQL checks passed");
        Ok(())
    })
    .await
    .expect("db_chat_topic_invitation_only failed");
}
