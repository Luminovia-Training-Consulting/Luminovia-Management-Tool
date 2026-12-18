//! Ported from `scripts/chat-replies-db-tests.mjs`.
//! Disposable PostgreSQL replay of actor-scoped, idempotent message replies.

use std::process::Stdio;
use std::str::FromStr;
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::{Connection, Executor, PgConnection, postgres::PgConnectOptions};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{collect_utf8, random_uuid};

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn history(
    db: &TestDatabase,
    who: &str,
    chat_room: &str,
    before: Option<&Value>,
    search: &str,
) -> Result<Value, QaError> {
    let (before_ts, before_id) = match before {
        Some(b) => (
            q(b["created_at"].as_str().expect("before.created_at")),
            q(b["id"].as_str().expect("before.id")),
        ),
        None => ("null".to_owned(), "null".to_owned()),
    };
    db.actor_json(
        who,
        &format!(
            "select public.chat_history_page({},\n                {before_ts},{before_id},{})",
            q(chat_room),
            q(search),
        ),
    )
    .await
}

async fn context(
    db: &TestDatabase,
    who: &str,
    message_id: &str,
    chat_room: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "select coalesce(public.chat_history_context({},{}),'null'::jsonb)",
            q(chat_room),
            q(message_id),
        ),
    )
    .await
}

async fn send(
    db: &TestDatabase,
    who: &str,
    to: &str,
    text: &str,
    key: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.send_message({},{},{})",
            q(to),
            q(text),
            q(key)
        ),
    )
    .await
}

async fn reply(
    db: &TestDatabase,
    who: &str,
    room: &str,
    target: &str,
    request: &str,
    text: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.send_chat_reply({},{},{},{},null,array[]::uuid[])",
            q(room),
            q(target),
            q(text),
            q(request),
        ),
    )
    .await
}

async fn preview(db: &TestDatabase, who: &str, room: &str, id: &str) -> Result<Value, QaError> {
    let val = db
        .actor_json(
            who,
            &format!(
                "select public.chat_reply_previews({},array[{}]::uuid[],array[1]::integer[])",
                q(room),
                q(id),
            ),
        )
        .await?;
    rpc_response("chat_reply_previews", 200, &val)?;
    Ok(val)
}

enum BlockerBackend {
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

struct AdvisoryBlocker {
    backend: Option<BlockerBackend>,
}

impl AdvisoryBlocker {
    async fn start(db: &TestDatabase, actor_b: &str) -> Result<Self, QaError> {
        let lock_sql = format!(
            "begin; select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('chat-send:'||{}::text,0));",
            q(actor_b)
        );
        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(url) = env_url {
            let opts = PgConnectOptions::from_str(&url)?.database(db.database());
            let mut conn = PgConnection::connect_with(&opts).await?;
            timeout(
                Duration::from_secs(10),
                conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(lock_sql))),
            )
            .await
            .map_err(|_| QaError::new("Advisory fixture did not become ready"))??;
            let (release_tx, release_rx) = oneshot::channel::<()>();
            let (done_tx, done_rx) = oneshot::channel::<Result<(), QaError>>();
            tokio::spawn(async move {
                let _ = release_rx.await;
                let res = conn
                    .execute("commit;")
                    .await
                    .map(|_| ())
                    .map_err(QaError::from);
                let _ = conn.close().await;
                let _ = done_tx.send(res);
            });
            return Ok(Self {
                backend: Some(BlockerBackend::Sqlx {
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
            .ok_or_else(|| QaError::new("Failed to open blocker stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| QaError::new("Failed to open blocker stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| QaError::new("Failed to open blocker stderr"))?;
        let stderr_task = tokio::spawn(collect_utf8(stderr));
        let mut lines = BufReader::new(stdout).lines();

        stdin
            .write_all(format!("{lock_sql}\n\\echo LOCK_READY\n").as_bytes())
            .await?;
        stdin.flush().await?;

        let wait_ready = async {
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) if line.contains("LOCK_READY") => return Ok(()),
                    Ok(Some(_)) => {}
                    Ok(None) => return Err(QaError::new("Advisory fixture closed early")),
                    Err(err) => return Err(QaError::from(err)),
                }
            }
        };

        let mut blocker = Self {
            backend: Some(BlockerBackend::Docker {
                child: Box::new(child),
                stdin: Some(stdin),
                stderr_task,
            }),
        };

        if let Err(err) = timeout(Duration::from_secs(10), wait_ready)
            .await
            .map_err(|_| QaError::new("Advisory fixture did not become ready"))
            .and_then(|r| r)
        {
            let _ = blocker.release().await;
            return Err(err);
        }
        Ok(blocker)
    }

    async fn release(&mut self) -> Result<(), QaError> {
        let Some(backend) = self.backend.take() else {
            return Ok(());
        };
        match backend {
            BlockerBackend::Sqlx {
                release_tx,
                done_rx,
            } => {
                let _ = release_tx.send(());
                done_rx
                    .await
                    .map_err(|_| QaError::new("Blocker task cancelled"))?
            }
            BlockerBackend::Docker {
                mut child,
                mut stdin,
                stderr_task,
            } => {
                if let Some(mut s) = stdin.take() {
                    s.write_all(b"commit;\n\\q\n").await?;
                    s.shutdown().await?;
                }
                let status = child.wait().await?;
                let err_text = stderr_task.await.unwrap_or_else(|_| Ok(String::new()))?;
                assert_eq!(status.code(), Some(0), "{err_text}");
                Ok(())
            }
        }
    }
}

fn ids_of(arr: &Value) -> Vec<String> {
    arr.as_array()
        .expect("array")
        .iter()
        .filter_map(|m| m["id"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn db_chat_replies() {
    if !qa::require_portal_test_mode("db_chat_replies") {
        return;
    }

    with_default_test_database("chat_replies", |db| async move {
        let a = random_uuid();
        let b = random_uuid();
        let foreign = random_uuid();

        let users_vals = [&a, &b, &foreign]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email)
                   values {users_vals};
   insert into public.user_roles(user_id,role) values ({},'lecturer'),({},'lecturer'),({},'lecturer');
   update public.profiles set display_name='Fictional actor';",
            q(&a),
            q(&b),
            q(&foreign),
        ))
        .await?;

        let room = db
            .actor(
                &a,
                &format!(
                    "select public.create_chat_group('Fictional topic',array[{}]::uuid[])",
                    q(&b)
                ),
            )
            .await?;
        let other = db
            .actor(
                &foreign,
                "select public.create_chat_group('Other private',array[]::uuid[])",
            )
            .await?;

        assert_eq!(history(&db, &a, &room, None, "").await?, json!([]));
        assert_rejected(history(&db, &foreign, &room, None, "").await, "42501");

        let parent = send(&db, &a, &room, "Reply parent before edit", &random_uuid()).await?;
        let outsider_parent =
            send(&db, &foreign, &other, "Foreign parent secret", &random_uuid()).await?;

        let key = random_uuid();
        let id = reply(&db, &b, &room, &parent, &key, "Reply content").await?;
        assert_eq!(
            reply(&db, &b, &room, &parent, &key, "Reply content").await?,
            id
        );

        let retry_receipt = db
            .sql(&format!(
                "select payload::text from private.chat_reply_requests
             where actor_id={} and request_id={}",
                q(&b),
                q(&key),
            ))
            .await?;
        assert!(
            retry_receipt.contains("chat-v1:"),
            "expected chat-v1: in {retry_receipt}"
        );
        assert!(
            !retry_receipt.contains("Reply content"),
            "did not expect Reply content in {retry_receipt}"
        );
        assert_eq!(
            db.sql("select has_table_privilege('authenticated','private.chat_reply_requests','select')")
                .await?,
            "f"
        );

        assert_rejected(
            reply(&db, &b, &room, &outsider_parent, &key, "Reply content").await,
            "22023",
        );
        assert_rejected(
            reply(&db, &b, &room, &outsider_parent, &random_uuid(), "Reply content").await,
            "42501",
        );

        assert_eq!(
            preview(&db, &b, &room, &id).await?[&id]["body"],
            "Reply parent before edit"
        );
        assert_eq!(preview(&db, &a, &room, &id).await?[&id]["id"], parent);
        assert_eq!(
            context(&db, &b, &id, &room).await?[0]["reply"]["id"],
            parent
        );
        assert_eq!(context(&db, &b, &outsider_parent, &room).await?, Value::Null);
        assert_rejected(context(&db, &foreign, &id, &room).await, "42501");
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.chat_history_context(uuid,uuid)','execute')")
                .await?,
            "f"
        );
        assert_rejected(preview(&db, &foreign, &room, &id).await, "42501");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.messages where id={}",
                q(&id)
            ))
            .await?,
            "1"
        );

        let prior = random_uuid();
        send(&db, &b, &room, "Legacy ordinary", &prior).await?;
        assert_rejected(
            reply(&db, &b, &room, &parent, &prior, "Legacy ordinary").await,
            "22023",
        );
        assert_rejected(
            db.actor(&b, "select * from private.chat_message_replies")
                .await,
            "42501",
        );

        let concurrent_key = random_uuid();
        let with_mention = || {
            let db = db.clone();
            let b = b.clone();
            let room = room.clone();
            let parent = parent.clone();
            let concurrent_key = concurrent_key.clone();
            let a = a.clone();
            async move {
                db.actor(
                    &b,
                    &format!(
                        "select public.send_chat_reply({},{},'Mention reply',{},null,array[{}]::uuid[])",
                        q(&room),
                        q(&parent),
                        q(&concurrent_key),
                        q(&a),
                    ),
                )
                .await
            }
        };
        let (c0, c1) = tokio::join!(with_mention(), with_mention());
        assert_eq!(c0?, c1?);

        let projected = db
            .actor_json(
                &a,
                &format!(
                    "select coalesce(json_agg(x),'[]') from public.chat_messages_with_mentions({},null,null,'Mention reply',40) x",
                    q(&room),
                ),
            )
            .await?;
        let projected_arr = projected.as_array().expect("projected array");
        assert_eq!(projected_arr.len(), 1);
        assert_eq!(projected_arr[0]["mentions"][0]["user_id"], a);

        db.actor(
            &a,
            &format!("select public.react_to_message({},'👍')", q(&id)),
        )
        .await?;

        let originals = db
            .actor_json(
                &b,
                &format!(
                    "select coalesce(jsonb_agg(to_jsonb(message) order by created_at desc, id desc),'[]')
            from public.chat_messages_with_mentions({},null,null,'',40) message",
                    q(&room),
                ),
            )
            .await?;
        let orig_arr = originals.as_array().expect("originals array");
        let orig_ids = orig_arr
            .iter()
            .map(|m| q(m["id"].as_str().expect("message.id")))
            .collect::<Vec<_>>()
            .join(",");
        let orig_versions = orig_arr
            .iter()
            .map(|m| {
                m["content_version"]
                    .as_i64()
                    .expect("message.content_version")
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(",");
        let replies = db
            .actor_json(
                &b,
                &format!(
                    "select public.chat_reply_previews({},
            array[{orig_ids}]::uuid[],
            array[{orig_versions}]::integer[])",
                    q(&room),
                ),
            )
            .await?;
        let replies_obj = replies.as_object().expect("replies object");

        let combined = history(&db, &b, &room, None, "").await?;
        let expected_combined: Vec<Value> = orig_arr
            .iter()
            .map(|msg| {
                let mut obj = msg.as_object().expect("msg object").clone();
                if let Some(msg_id) = msg["id"].as_str()
                    && let Some(r) = replies_obj.get(msg_id)
                {
                    obj.insert("reply".to_owned(), r.clone());
                }
                Value::Object(obj)
            })
            .collect();
        assert_eq!(combined, Value::Array(expected_combined));

        let combined_arr = combined.as_array().expect("combined array");
        let parent_entry = combined_arr
            .iter()
            .find(|m| m["id"] == parent)
            .expect("parent in combined");
        assert!(
            !parent_entry
                .as_object()
                .expect("parent obj")
                .contains_key("reply")
        );
        let reply_entry = combined_arr
            .iter()
            .find(|m| m["id"] == id)
            .expect("reply in combined");
        assert_eq!(
            reply_entry["reactions"],
            json!([{ "emoji": "👍", "count": 1, "mine": false }])
        );

        let mut expected_mention = projected_arr[0].as_object().expect("projected obj").clone();
        expected_mention.insert(
            "reply".to_owned(),
            json!({
                "id": parent,
                "sender_name": "Fictional actor",
                "body": "Reply parent before edit",
            }),
        );
        assert_eq!(
            history(&db, &a, &room, None, "Mention reply").await?,
            Value::Array(vec![Value::Object(expected_mention)])
        );

        assert_rejected(
            db.actor(
                &b,
                &format!(
                    "select public.send_chat_reply({},{},'Mention reply',{},null,array[]::uuid[])",
                    q(&room),
                    q(&parent),
                    q(&concurrent_key),
                ),
            )
            .await,
            "22023",
        );

        assert_eq!(
            db.sql("select has_function_privilege('anon','public.send_chat_reply(uuid,uuid,text,uuid,uuid,uuid[])','execute')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.chat_reply_previews(uuid,uuid[],integer[])','execute')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.chat_history_page(uuid,timestamptz,uuid,text)','execute')")
                .await?,
            "f"
        );

        // A timestamp tie crosses the page boundary. The normal insert trigger
        // encrypts these synthetic bodies without using the send rate limit.
        let boundary_room = db
            .actor(
                &a,
                &format!(
                    "select public.create_chat_group('Fictional page boundary',array[{}]::uuid[])",
                    q(&b)
                ),
            )
            .await?;
        let mut tied_ids: Vec<String> = (0..43).map(|_| random_uuid()).collect();
        tied_ids.sort();
        tied_ids.reverse();
        let tied_sql_arr = tied_ids.iter().map(|s| q(s)).collect::<Vec<_>>().join(",");
        db.sql(&format!(
            "insert into public.messages(id,room_id,sender_id,client_id,request_hash,body,created_at)
            select message.id,{},{},gen_random_uuid(),'fixture',
              'Tied fictional message',
              '2044-01-01T12:00:00Z'
            from unnest(array[{tied_sql_arr}]::uuid[]) message(id)",
            q(&boundary_room),
            q(&a),
        ))
        .await?;

        db.actor(
            &b,
            &format!("select public.hide_chat_message({})", q(&tied_ids[0])),
        )
        .await?;

        let first_page = history(&db, &b, &boundary_room, None, "").await?;
        let first_page_arr = first_page.as_array().expect("firstPage");
        let second_page =
            history(&db, &b, &boundary_room, first_page_arr.last(), "").await?;
        assert_eq!(first_page_arr.len(), 40);
        let mut combined_boundary_ids = ids_of(&first_page);
        combined_boundary_ids.extend(ids_of(&second_page));
        assert_eq!(combined_boundary_ids, tied_ids[1..]);

        let second_page_arr = second_page.as_array().expect("secondPage");
        assert_eq!(
            history(&db, &b, &boundary_room, second_page_arr.last(), "").await?,
            json!([])
        );
        assert_eq!(
            ids_of(&context(&db, &b, &tied_ids[35], &boundary_room).await?),
            tied_ids[35..]
        );
        let oldest_id = tied_ids.last().expect("oldest tied id");
        let linked_oldest = context(&db, &b, oldest_id, &boundary_room).await?;
        assert_eq!(ids_of(&linked_oldest), vec![oldest_id.clone()]);
        assert_eq!(linked_oldest[0]["body"], "Tied fictional message");
        assert_eq!(
            context(&db, &b, &tied_ids[0], &boundary_room).await?,
            Value::Null
        );
        println!(
            "PASS reply retries and parent are bound, foreign rooms and prior normal-send keys are rejected"
        );

        db.actor(
            &a,
            &format!(
                "select public.edit_message({},'Edited parent no snapshot')",
                q(&parent)
            ),
        )
        .await?;
        assert_eq!(
            preview(&db, &b, &room, &id).await?[&id]["body"],
            "Edited parent no snapshot"
        );
        let hist_b = history(&db, &b, &room, None, "").await?;
        let reply_in_hist = hist_b
            .as_array()
            .expect("hist_b")
            .iter()
            .find(|m| m["id"] == id)
            .expect("reply in hist_b");
        assert_eq!(reply_in_hist["reply"]["body"], "Edited parent no snapshot");

        // The history RPC may have returned the former child/page text just before
        // the edit committed; the second call must not certify that stale page.
        assert_rejected(
            db.actor(
                &a,
                &format!(
                    "select public.chat_reply_previews({},array[{}]::uuid[],array[1]::integer[])",
                    q(&room),
                    q(&parent),
                ),
            )
            .await,
            "40001",
        );

        let old_parent_version: i64 = db
            .sql(&format!(
                "select content_version from public.messages where id={}",
                q(&parent)
            ))
            .await?
            .parse()
            .map_err(|e| QaError::new(format!("parse content_version: {e}")))?;

        db.actor(
            &b,
            &format!("select public.hide_chat_message({})", q(&parent)),
        )
        .await?;
        assert_eq!(context(&db, &b, &parent, &room).await?, Value::Null);
        assert_rejected(
            db.actor(
                &b,
                &format!(
                    "select public.chat_reply_previews({},array[{},{}]::uuid[],array[{old_parent_version},1]::integer[])",
                    q(&room),
                    q(&parent),
                    q(&id),
                ),
            )
            .await,
            "40001",
        );
        assert_eq!(preview(&db, &b, &room, &id).await?[&id], Value::Null);
        assert_eq!(
            preview(&db, &a, &room, &id).await?[&id]["body"],
            "Edited parent no snapshot"
        );

        let hidden_parent = history(&db, &b, &room, None, "").await?;
        let hidden_arr = hidden_parent.as_array().expect("hidden_parent");
        assert!(!hidden_arr.iter().any(|m| m["id"] == parent));
        assert_eq!(
            hidden_arr
                .iter()
                .find(|m| m["id"] == id)
                .expect("reply after hide")["reply"],
            Value::Null
        );

        assert_rejected(
            reply(&db, &b, &room, &parent, &random_uuid(), "Reply content").await,
            "42501",
        );

        let scope = db
            .sql_json(&format!(
                "select private.deletion_snapshot('message',{})",
                q(&parent)
            ))
            .await?;
        assert_eq!(scope["counts"]["private.chat_message_replies"], 2);
        assert!(
            !scope["blockers"]
                .as_array()
                .expect("blockers")
                .iter()
                .any(|entry| entry["kind"] == "private.chat_message_replies")
        );

        db.actor(
            &a,
            &format!("select public.delete_message({})", q(&parent)),
        )
        .await?;
        assert_eq!(context(&db, &a, &parent, &room).await?, Value::Null);
        assert_rejected(
            db.actor(
                &a,
                &format!(
                    "select public.chat_reply_previews({},array[{}]::uuid[],array[{old_parent_version}]::integer[])",
                    q(&room),
                    q(&parent),
                ),
            )
            .await,
            "40001",
        );
        assert_eq!(preview(&db, &a, &room, &id).await?[&id], Value::Null);
        let hist_a = history(&db, &a, &room, None, "").await?;
        assert_eq!(
            hist_a
                .as_array()
                .expect("hist_a")
                .iter()
                .find(|m| m["id"] == id)
                .expect("reply after delete")["reply"],
            Value::Null
        );
        assert_eq!(
            reply(&db, &b, &room, &parent, &key, "Reply content").await?,
            id
        );

        // A prior successful retry must not return its receipt after its advisory-lock
        // wait outlives membership revocation. Observe the actual blocked backend.
        let mut blocker = AdvisoryBlocker::start(&db, &b).await?;

        // First page succeeds before revocation; a later preview request must fail
        // closed even if no Realtime event is delivered to this client.
        let earlier_page = db
            .actor_json(
                &b,
                &format!(
                    "select coalesce(json_agg(x),'[]') from public.chat_messages_with_mentions({},null,null,'',40) x",
                    q(&room),
                ),
            )
            .await?;
        assert!(
            earlier_page
                .as_array()
                .expect("earlier_page")
                .iter()
                .any(|item| item["id"] == id)
        );

        let waiting = {
            let db = db.clone();
            let b = b.clone();
            let room = room.clone();
            let parent = parent.clone();
            let key = key.clone();
            tokio::spawn(async move { reply(&db, &b, &room, &parent, &key, "Reply content").await })
        };

        let body_res: Result<(), QaError> = async {
            let mut observed = false;
            for _ in 0..100 {
                let count = db
                    .sql(
                        "select count(*) from pg_catalog.pg_stat_activity where wait_event_type='Lock' and wait_event='advisory' and query like '%send_chat_reply%'",
                    )
                    .await?;
                if count.parse::<i64>().unwrap_or(0) > 0 {
                    observed = true;
                    break;
                }
                sleep(Duration::from_millis(30)).await;
            }
            assert!(
                observed,
                "Reply retry must really be waiting on the advisory lock"
            );
            db.actor(
                &a,
                &format!(
                    "select public.manage_chat_member({},{},true)",
                    q(&room),
                    q(&b)
                ),
            )
            .await?;
            Ok(())
        }
        .await;

        let release_res = blocker.release().await;
        body_res?;
        release_res?;

        let result = waiting
            .await
            .map_err(|e| QaError::new(format!("waiting task panicked: {e}")))?;
        let err = result.expect_err("Revoked retry must not return its former reply ID");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        assert_rejected(preview(&db, &b, &room, &id).await, "42501");
        assert_rejected(history(&db, &b, &room, None, "").await, "42501");
        assert_rejected(context(&db, &b, &id, &room).await, "42501");
        assert_rejected(
            reply(&db, &b, &room, &parent, &key, "Reply content").await,
            "42501",
        );

        println!(
            "PASS previews re-read current edits, hide/deletion/revocation never return parent content, and deletion scope includes the edge"
        );
        Ok(())
    })
    .await
    .expect("db_chat_replies failed");
}
