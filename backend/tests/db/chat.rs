//! Ported from `scripts/chat-db-tests.mjs`.
//! Chat permission and transaction tests on actual PostgreSQL, in a disposable DB.
//! Auth helpers are compatible stubs here; the separate chat-api-check uses real JWTs/realtime.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::qa::QaError;
use crate::qa::db::{container_sql, execute_url_sql, q, replay_fixture_history};
use crate::qa::util::random_uuid;

#[derive(Clone, Copy)]
enum SqlArg<'a> {
    Null,
    Bool(bool),
    Num(i64),
    Str(&'a str),
}

impl<'a> SqlArg<'a> {
    fn to_sql(self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Num(n) => n.to_string(),
            Self::Str(s) => q(s),
        }
    }
}

fn format_args(args: &[SqlArg<'_>]) -> String {
    args.iter()
        .map(|arg| arg.to_sql())
        .collect::<Vec<_>>()
        .join(",")
}

struct ChatDb {
    container: String,
    database: String,
    database_url: Option<String>,
}

impl ChatDb {
    async fn start() -> Result<ChatDbGuard, QaError> {
        let container = std::env::var("PORTAL_DB_CONTAINER")
            .unwrap_or_else(|_| "supabase_db_luminovia-portal".to_owned());
        let database = format!("chat_test_{}", random_uuid().replace('-', ""));
        let database_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        let db = Arc::new(Self {
            container,
            database,
            database_url,
        });
        db.sql_on("postgres", &format!("create database {}", db.database))
            .await?;

        Ok(ChatDbGuard {
            db: Some(db),
            dropped: false,
        })
    }

    async fn sql_on(&self, target: &str, text: &str) -> Result<String, QaError> {
        match &self.database_url {
            Some(url) => execute_url_sql(url, target, text).await,
            None => container_sql(&self.container, target, text, false).await,
        }
    }

    async fn sql(&self, text: &str) -> Result<String, QaError> {
        self.sql_on(&self.database, text).await
    }

    async fn sql_json(&self, text: &str) -> Result<Value, QaError> {
        let raw = self.sql(text).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    async fn actor_with_aal(
        &self,
        id: &str,
        aal: &str,
        statement: &str,
    ) -> Result<String, QaError> {
        let claims = json!({
            "sub": id,
            "aal": aal,
            "role": "authenticated",
        })
        .to_string();
        self.sql(&format!(
            "begin;set local role authenticated;set local request.jwt.claims={};{};commit;",
            q(&claims),
            statement
        ))
        .await
    }

    async fn actor(&self, id: &str, statement: &str) -> Result<String, QaError> {
        self.actor_with_aal(id, "aal1", statement).await
    }

    async fn actor_json(&self, id: &str, statement: &str) -> Result<Value, QaError> {
        let raw = self.actor(id, statement).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    async fn value_aal(
        &self,
        id: &str,
        fn_name: &str,
        args: &[SqlArg<'_>],
        aal: &str,
    ) -> Result<String, QaError> {
        self.actor_with_aal(
            id,
            aal,
            &format!("select public.{fn_name}({})", format_args(args)),
        )
        .await
    }

    async fn value(&self, id: &str, fn_name: &str, args: &[SqlArg<'_>]) -> Result<String, QaError> {
        self.value_aal(id, fn_name, args, "aal1").await
    }

    async fn rows_aal(
        &self,
        id: &str,
        fn_name: &str,
        args: &[SqlArg<'_>],
        aal: &str,
    ) -> Result<Vec<Value>, QaError> {
        let raw = self
            .actor_with_aal(
                id,
                aal,
                &format!(
                    "select coalesce(json_agg(x),'[]') from public.{fn_name}({}) x",
                    format_args(args)
                ),
            )
            .await?;
        let parsed: Vec<Value> = serde_json::from_str(&raw)?;
        Ok(parsed)
    }

    async fn rows(
        &self,
        id: &str,
        fn_name: &str,
        args: &[SqlArg<'_>],
    ) -> Result<Vec<Value>, QaError> {
        self.rows_aal(id, fn_name, args, "aal1").await
    }

    async fn msg_with_key(
        &self,
        who: &str,
        room: &str,
        body: &str,
        key: &str,
        document: Option<&str>,
    ) -> Result<String, QaError> {
        let doc_arg = match document {
            Some(doc) => SqlArg::Str(doc),
            None => SqlArg::Null,
        };
        self.value(
            who,
            "send_message",
            &[
                SqlArg::Str(room),
                SqlArg::Str(body),
                SqlArg::Str(key),
                doc_arg,
            ],
        )
        .await
    }

    async fn msg(&self, who: &str, room: &str, body: &str) -> Result<String, QaError> {
        let key = random_uuid();
        self.msg_with_key(who, room, body, &key, None).await
    }
}

struct ChatDbGuard {
    db: Option<Arc<ChatDb>>,
    dropped: bool,
}

impl ChatDbGuard {
    fn arc(&self) -> Arc<ChatDb> {
        Arc::clone(self.db.as_ref().expect("ChatDbGuard still active"))
    }

    async fn cleanup(mut self) -> Result<(), QaError> {
        self.dropped = true;
        if let Some(db) = self.db.take() {
            db.sql_on(
                "postgres",
                &format!("drop database if exists {} with(force)", db.database),
            )
            .await?;
        }
        Ok(())
    }
}

impl Drop for ChatDbGuard {
    fn drop(&mut self) {
        if self.dropped {
            return;
        }
        let Some(db) = self.db.take() else {
            return;
        };
        let drop_stmt = format!("drop database if exists {} with(force)", db.database);
        match &db.database_url {
            Some(url) => {
                let url = url.clone();
                let handle = std::thread::spawn(move || {
                    if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        let _ = rt.block_on(execute_url_sql(&url, "postgres", &drop_stmt));
                    }
                });
                let _ = handle.join();
            }
            None => {
                let _ = std::process::Command::new("docker")
                    .args([
                        "exec",
                        "-i",
                        &db.container,
                        "psql",
                        "-U",
                        "postgres",
                        "-d",
                        "postgres",
                        "-X",
                        "-qAt",
                        "-v",
                        "ON_ERROR_STOP=1",
                        "-c",
                        &drop_stmt,
                    ])
                    .output();
            }
        }
    }
}

async fn takeover_lecturer_fixtures(
    db: &ChatDb,
    lecturers: &[&str],
    with_contract: bool,
) -> Result<(), QaError> {
    for &lecturer in lecturers {
        let document = random_uuid();
        let version = random_uuid();
        let request = random_uuid();
        let hash = "a".repeat(64);
        let obj_path = format!("{lecturer}/{version}");
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n\
               values ({doc},{own},{own},'personal','cv','Fixture.pdf','application/pdf',1,'clean',{req});\n\
             insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)\n\
               values ({ver},{doc},{own},{req},1,{obj},'Fixture.pdf','application/pdf',1,'clean',{h},null);\n\
             update public.documents set current_version_id={ver} where id={doc};",
            doc = q(&document),
            own = q(lecturer),
            req = q(&request),
            ver = q(&version),
            obj = q(&obj_path),
            h = q(&hash),
        ))
        .await?;
    }
    if with_contract && !lecturers.is_empty() {
        let values = lecturers
            .iter()
            .map(|id| format!("({},'active','2000-01-01Z',1)", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into public.contracts(user_id,status,effective_from,version) values {values}"
        ))
        .await?;
    }
    Ok(())
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn assert_err_matches_ci<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected query/RPC rejection");
    let lower_msg = err.message.to_ascii_lowercase();
    let lower_pat = pattern.to_ascii_lowercase();
    assert!(
        lower_msg.contains(&lower_pat) || err.matches(pattern),
        "expected error matching '{pattern}' (case-insensitive), got: {err}"
    );
}

fn sorted_keys(obj: &Value) -> Vec<String> {
    let mut keys: Vec<String> = obj
        .as_object()
        .expect("expected JSON object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

#[derive(Default)]
struct LegacyFixtureIds {
    room: String,
    message: String,
    mention_message: String,
    reply_message: String,
}

#[test]
fn db_chat() {
    if !crate::qa::require_portal_test_mode("db_chat") {
        return;
    }

    const STACK_SIZE: usize = 16 * 1024 * 1024;
    let handle = std::thread::Builder::new()
        .name("db_chat".to_owned())
        .stack_size(STACK_SIZE)
        .spawn(|| {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to build tokio runtime for db_chat");
            rt.block_on(async {
                let guard = ChatDb::start().await.expect("failed to start chat test db");
                let db = guard.arc();
                let res = Box::pin(run_chat_suite(db)).await;
                let cleanup_res = guard.cleanup().await;
                res.expect("db_chat failed");
                cleanup_res.expect("failed to drop chat test db");
            });
        })
        .expect("failed to spawn db_chat thread");
    if let Err(payload) = handle.join() {
        std::panic::resume_unwind(payload);
    }
}

struct ChatCtx<'a> {
    db: &'a Arc<ChatDb>,
    a: String,
    b: String,
    c: String,
    admin: String,
    participant: String,
    outsider: String,
    dm: String,
    key: String,
    first: String,
    group: String,
    checks: usize,
}

async fn run_chat_suite(db: Arc<ChatDb>) -> Result<(), QaError> {
    let mut ctx = ChatCtx {
        db: &db,
        a: random_uuid(),
        b: random_uuid(),
        c: random_uuid(),
        admin: random_uuid(),
        participant: random_uuid(),
        outsider: random_uuid(),
        dm: String::new(),
        key: String::new(),
        first: String::new(),
        group: String::new(),
        checks: 0,
    };

    Box::pin(run_legacy_migration(&mut ctx)).await?;
    Box::pin(run_dm_directory_pins_and_retry(&mut ctx)).await?;
    Box::pin(run_encryption_history_hiding_and_search(&mut ctx)).await?;
    Box::pin(run_edits_reactions_deletes_general_and_groups(&mut ctx)).await?;
    Box::pin(run_pin_order_revocation_and_course_channels(&mut ctx)).await?;
    Box::pin(run_validation_suspension_rate_limit_and_rls(&mut ctx)).await?;

    println!(
        "\n{} chat PostgreSQL checks passed (including concurrent DM and send races).",
        ctx.checks
    );
    Ok(())
}

async fn run_legacy_migration(ctx: &mut ChatCtx<'_>) -> Result<(), QaError> {
    let db = ctx.db;
    let a = ctx.a.as_str();
    let b = ctx.b.as_str();
    let c = ctx.c.as_str();
    let admin = ctx.admin.as_str();
    let participant = ctx.participant.as_str();
    let outsider = ctx.outsider.as_str();

    let legacy_actor = random_uuid();
    let legacy_peer = random_uuid();
    let legacy_message_key = random_uuid();
    let legacy_mention_key = random_uuid();
    let legacy_reply_key = random_uuid();
    let legacy_state = Arc::new(Mutex::new(LegacyFixtureIds::default()));

    // Provide the publication without starting a service. The API suite also
    // checks the actual Realtime payload assembled for authenticated sessions.
    db.sql(
        "create publication supabase_realtime;\n\
 create schema auth;create schema extensions;create table auth.users(id uuid primary key,email text,email_confirmed_at timestamptz default now(),created_at timestamptz default clock_timestamp());\n\
 create function auth.uid() returns uuid language sql stable as $$select (nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub')::uuid$$;\n\
 create function auth.jwt() returns jsonb language sql stable as $$select coalesce(nullif(current_setting('request.jwt.claims',true),'')::jsonb,'{}'::jsonb)$$; \n\
 grant usage on schema auth to authenticated,anon,service_role;grant execute on all functions in schema auth to authenticated,anon,service_role;",
    )
    .await?;

    {
        let db_setup = Arc::clone(db);
        let legacy_actor_c = legacy_actor.clone();
        let legacy_peer_c = legacy_peer.clone();
        let legacy_message_key_c = legacy_message_key.clone();
        let legacy_mention_key_c = legacy_mention_key.clone();
        let legacy_reply_key_c = legacy_reply_key.clone();
        let legacy_state_c = legacy_state.clone();
        replay_fixture_history(
            &db.container,
            &db.database,
            None,
            Some("20261126012000_encrypt_stored_chat_text.sql"),
            Some(Box::new(move || {
                Box::pin(async move {
                    db_setup
                        .sql(&format!(
                            "insert into auth.users(id,email)\n\
                              values ({actor_q},'legacy-chat-a@example.invalid'),\n\
                                ({peer_q},'legacy-chat-b@example.invalid');\n\
                              insert into public.user_roles(user_id,role)\n\
                              values ({actor_q},'lecturer'),({peer_q},'lecturer');",
                            actor_q = q(&legacy_actor_c),
                            peer_q = q(&legacy_peer_c),
                        ))
                        .await?;
                    let room = db_setup
                        .value(&legacy_actor_c, "create_dm", &[SqlArg::Str(&legacy_peer_c)])
                        .await?;
                    let message = db_setup
                        .msg_with_key(
                            &legacy_actor_c,
                            &room,
                            "Legacy original text",
                            &legacy_message_key_c,
                            None,
                        )
                        .await?;
                    db_setup
                        .value(
                            &legacy_actor_c,
                            "edit_message",
                            &[SqlArg::Str(&message), SqlArg::Str("Legacy edited text")],
                        )
                        .await?;
                    let mention_message = db_setup
                        .actor(
                            &legacy_actor_c,
                            &format!(
                                "select public.send_message_with_mentions({},'Legacy mention text',{},null,array[]::uuid[])",
                                q(&room),
                                q(&legacy_mention_key_c),
                            ),
                        )
                        .await?;
                    let reply_message = db_setup
                        .actor(
                            &legacy_actor_c,
                            &format!(
                                "select public.send_chat_reply({},{},'Legacy reply text',{},null,array[]::uuid[])",
                                q(&room),
                                q(&message),
                                q(&legacy_reply_key_c),
                            ),
                        )
                        .await?;

                    let mut guard = legacy_state_c.lock().expect("legacy state mutex");
                    guard.room = room;
                    guard.message = message;
                    guard.mention_message = mention_message;
                    guard.reply_message = reply_message;
                    Ok(())
                })
            })),
        )
        .await?;
    }

    let (legacy_room, legacy_message, legacy_mention_message, legacy_reply_message) = {
        let guard = legacy_state.lock().expect("legacy state mutex");
        (
            guard.room.clone(),
            guard.message.clone(),
            guard.mention_message.clone(),
            guard.reply_message.clone(),
        )
    };

    let users_values = [a, b, c, admin, participant, outsider]
        .iter()
        .map(|id| format!("('{id}')"))
        .collect::<Vec<_>>()
        .join(",");
    db.sql(&format!(
        "insert into auth.users(id) values {users_values};\n\
 insert into public.user_roles(user_id,role) values('{a}','lecturer'),('{b}','lecturer'),('{c}','senior_lecturer'),('{admin}','admin'),('{participant}','participant'),('{outsider}','participant');\n\
 update public.profiles set display_name=case id when '{a}' then 'Fictional Alpha' when '{b}' then 'Fictional Beta' else 'Fictional Other' end;"
    ))
    .await?;

    // 1. Legacy plaintext, revisions and retry receipts migrate without changing versions or idempotent outcomes
    {
        let stored = db
            .sql(&format!(
                "select body from public.messages where id={}",
                q(&legacy_message)
            ))
            .await?;
        assert!(stored.starts_with("chat-v1:"), "{stored}");
        assert_ne!(stored, "Legacy edited text");
        assert_eq!(
            db.sql(&format!(
                "select content_version from public.messages where id={}",
                q(&legacy_message)
            ))
            .await?,
            "2"
        );
        let rev_row = db
            .sql(&format!(
                "select id||'|'||previous_body from public.chat_message_revisions\n                     where message_id={} order by created_at limit 1",
                q(&legacy_message)
            ))
            .await?;
        let (revision_id, revision_ciphertext) = rev_row
            .split_once('|')
            .ok_or_else(|| QaError::new(format!("Expected '|' in revision row: {rev_row}")))?;
        assert!(
            revision_ciphertext.starts_with("chat-v1:"),
            "{revision_ciphertext}"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.chat_decrypt_text({},{})",
                q(&format!(
                    "revision:{revision_id}:{legacy_message}:previous_body"
                )),
                q(revision_ciphertext),
            ))
            .await?,
            "Legacy original text"
        );
        let mention_ciphertext = db
            .sql(&format!(
                "select payload::text from private.chat_mention_requests\n                 where actor_id={} and request_id={}",
                q(&legacy_actor),
                q(&legacy_mention_key),
            ))
            .await?;
        assert!(
            mention_ciphertext.contains("chat-v1:"),
            "{mention_ciphertext}"
        );
        assert!(!mention_ciphertext.contains("Legacy mention text"));
        let mention_payload: Value = db
            .sql_json(&format!(
                "select private.chat_decrypt_request({},payload)::text\n                     from private.chat_mention_requests where actor_id={} and request_id={}",
                q(&format!("mention-request:{legacy_actor}:{legacy_mention_key}")),
                q(&legacy_actor),
                q(&legacy_mention_key),
            ))
            .await?;
        assert_eq!(mention_payload["body"], "Legacy mention text");
        let reply_ciphertext = db
            .sql(&format!(
                "select payload::text from private.chat_reply_requests\n                 where actor_id={} and request_id={}",
                q(&legacy_actor),
                q(&legacy_reply_key),
            ))
            .await?;
        assert!(reply_ciphertext.contains("chat-v1:"), "{reply_ciphertext}");
        assert!(!reply_ciphertext.contains("Legacy reply text"));
        let reply_payload: Value = db
            .sql_json(&format!(
                "select private.chat_decrypt_request({},payload)::text\n                     from private.chat_reply_requests where actor_id={} and request_id={}",
                q(&format!("reply-request:{legacy_actor}:{legacy_reply_key}")),
                q(&legacy_actor),
                q(&legacy_reply_key),
            ))
            .await?;
        assert_eq!(reply_payload["body"], "Legacy reply text");
        assert_eq!(
            db.msg_with_key(
                &legacy_actor,
                &legacy_room,
                "Legacy original text",
                &legacy_message_key,
                None,
            )
            .await?,
            legacy_message
        );
        assert_eq!(
            db.actor(
                &legacy_actor,
                &format!(
                    "select public.send_message_with_mentions({},'Legacy mention text',{},null,array[]::uuid[])",
                    q(&legacy_room),
                    q(&legacy_mention_key),
                ),
            )
            .await?,
            legacy_mention_message
        );
        assert_eq!(
            db.actor(
                &legacy_actor,
                &format!(
                    "select public.send_chat_reply({},{},'Legacy reply text',{},null,array[]::uuid[])",
                    q(&legacy_room),
                    q(&legacy_message),
                    q(&legacy_reply_key),
                ),
            )
            .await?,
            legacy_reply_message
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Legacy plaintext, revisions and retry receipts migrate without changing versions or idempotent outcomes"
    );
    Ok(())
}

async fn run_dm_directory_pins_and_retry(ctx: &mut ChatCtx<'_>) -> Result<(), QaError> {
    let db = ctx.db;
    let a = ctx.a.as_str();
    let b = ctx.b.as_str();
    let admin = ctx.admin.as_str();
    let participant = ctx.participant.as_str();
    let outsider = ctx.outsider.as_str();

    // 2. Concurrent opposing DM requests return one canonical private room
    let dm: String;
    {
        let args_ab = [SqlArg::Str(b)];
        let args_ba = [SqlArg::Str(a)];
        let args_ab2 = [SqlArg::Str(b)];
        let (r1, r2, r3) = tokio::join!(
            db.value(a, "create_dm", &args_ab),
            db.value(b, "create_dm", &args_ba),
            db.value(a, "create_dm", &args_ab2),
        );
        let r = [r1?, r2?, r3?];
        let distinct: HashSet<&String> = r.iter().collect();
        assert_eq!(distinct.len(), 1);
        dm = r[0].clone();
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members where room_id='{dm}'"
            ))
            .await?,
            "2"
        );
    }
    ctx.dm = dm;
    let dm = ctx.dm.as_str();
    ctx.checks += 1;
    println!("PASS Concurrent opposing DM requests return one canonical private room");

    // 3. Names-only directory has current staff permissions and no participant/private profile spill
    {
        let contacts = db.rows(a, "chat_contacts", &[]).await?;
        assert!(contacts.iter().any(|x| x["id"] == b));
        assert!(!contacts.iter().any(|x| x["id"] == participant));
        assert_eq!(
            sorted_keys(&contacts[0]),
            vec!["display_name", "id", "roles"]
        );
        assert_eq!(
            db.rows(participant, "chat_contacts", &[]).await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            db.actor(
                a,
                &format!("select count(*) from public.profiles where id='{b}'")
            )
            .await?,
            "0"
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Names-only directory has current staff permissions and no participant/private profile spill"
    );

    // 4. Administrator cannot list, read, send to or inspect revisions of another private DM
    {
        assert_eq!(
            db.rows(admin, "chat_rooms_list", &[]).await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            db.actor_with_aal(
                admin,
                "aal1",
                &format!("select count(*) from public.chat_rooms where id='{dm}'"),
            )
            .await?,
            "0"
        );
        assert_err_matches_ci(
            db.rows(admin, "chat_messages", &[SqlArg::Str(dm)]).await,
            "access denied",
        );
        assert_err_matches_ci(db.msg(admin, dm, "forged").await, "access denied");
    }
    ctx.checks += 1;
    println!(
        "PASS Administrator cannot list, read, send to or inspect revisions of another private DM"
    );

    // 5. Chat filters show only current rooms and authorized contact labels
    {
        let facets = |id: &str| {
            let db = Arc::clone(db);
            let id = id.to_owned();
            async move {
                let raw = db.value(&id, "chat_directory_filters", &[]).await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                Ok::<Value, QaError>(parsed)
            }
        };
        assert_eq!(
            facets(a).await?,
            json!([{
                "room_id": dm,
                "category": "lecturer",
                "facet_key": b,
                "label": "Fictional Beta",
            }])
        );
        assert_eq!(facets(admin).await?, json!([]));
        assert_eq!(facets(outsider).await?, json!([]));
        assert_eq!(
            db.sql("select has_function_privilege('anon', 'public.chat_directory_filters()', 'execute')")
                .await?,
            "f"
        );
    }
    ctx.checks += 1;
    println!("PASS Chat filters show only current rooms and authorized contact labels");

    // 6. Pins are personal, persist server-side and reject forged room access
    {
        assert_eq!(db.value(a, "chat_pinned_rooms", &[]).await?, "{}");
        db.value(a, "set_chat_pin", &[SqlArg::Str(dm), SqlArg::Bool(true)])
            .await?;
        assert!(db.value(a, "chat_pinned_rooms", &[]).await?.contains(dm));
        assert_eq!(db.value(b, "chat_pinned_rooms", &[]).await?, "{}");
        assert_err_matches_ci(
            db.value_aal(
                admin,
                "set_chat_pin",
                &[SqlArg::Str(dm), SqlArg::Bool(true)],
                "aal2",
            )
            .await,
            "access denied",
        );
        assert_err_matches_ci(
            db.value(a, "set_chat_pin", &[SqlArg::Str(dm), SqlArg::Null])
                .await,
            "Invalid pin",
        );
        assert!(db.value(a, "chat_pinned_rooms", &[]).await?.contains(dm));
        db.value(a, "set_chat_pin", &[SqlArg::Str(dm), SqlArg::Bool(false)])
            .await?;
        assert_eq!(db.value(a, "chat_pinned_rooms", &[]).await?, "{}");
    }
    ctx.checks += 1;
    println!("PASS Pins are personal, persist server-side and reject forged room access");

    // 7. Message retry preserves one row and one notification; altered body/key is rejected
    let key = random_uuid();
    let first: String;
    {
        first = db.msg_with_key(a, dm, "Hallo Beta", &key, None).await?;
        assert_eq!(
            db.msg_with_key(a, dm, "Hallo Beta", &key, None).await?,
            first
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.messages where room_id='{dm}'"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id='{first}'"
            ))
            .await?,
            "1"
        );
        let stored_body = db
            .sql(&format!(
                "select body from public.messages where id='{first}'"
            ))
            .await?;
        assert!(stored_body.starts_with("chat-v1:"), "{stored_body}");
        assert_ne!(stored_body, "Hallo Beta");
        assert_err_matches(
            db.msg_with_key(a, dm, "Altered content", &key, None).await,
            "Idempotency key conflicts",
        );
    }
    ctx.key = key;
    ctx.first = first;
    ctx.checks += 1;
    println!(
        "PASS Message retry preserves one row and one notification; altered body/key is rejected"
    );
    Ok(())
}

async fn run_encryption_history_hiding_and_search(ctx: &mut ChatCtx<'_>) -> Result<(), QaError> {
    let db = ctx.db;
    let a = ctx.a.as_str();
    let b = ctx.b.as_str();
    let admin = ctx.admin.as_str();
    let dm = ctx.dm.as_str();
    let first = ctx.first.as_str();

    // 8. Stored text is authenticated ciphertext bound to its row and inaccessible to API roles
    {
        let context = format!("message:{first}:{dm}:body");
        let ciphertext = db
            .sql(&format!(
                "select body from public.messages where id={}",
                q(first)
            ))
            .await?;
        assert!(ciphertext.starts_with("chat-v1:"), "{ciphertext}");
        assert_ne!(ciphertext, "Hallo Beta");
        assert_eq!(
            db.sql(
                "select has_table_privilege('authenticated','private.chat_encryption_keys','select') or has_function_privilege('authenticated','private.chat_decrypt_text(text,text)','execute')",
            )
            .await?,
            "f"
        );
        let prefix = &ciphertext[..ciphertext.len() - 1];
        let replacement = if ciphertext.ends_with('0') { "1" } else { "0" };
        let damaged = format!("{prefix}{replacement}");
        assert_err_matches(
            db.sql(&format!(
                "select private.chat_decrypt_text({},{})",
                q(&context),
                q(&damaged)
            ))
            .await,
            "Chat ciphertext unavailable",
        );
        assert_err_matches(
            db.sql(&format!(
                "select private.chat_decrypt_text('other-row',{})",
                q(&ciphertext)
            ))
            .await,
            "Chat ciphertext unavailable",
        );
        assert_err_matches(
            db.sql(&format!(
                "begin;\n                     delete from private.chat_encryption_keys where version=1;\n                     select private.chat_decrypt_text({},{});\n                     rollback;",
                q(&context),
                q(&ciphertext)
            ))
            .await,
            "Chat ciphertext unavailable",
        );
        assert_eq!(
            db.rows(b, "chat_messages", &[SqlArg::Str(dm)]).await?[0]["body"],
            "Hallo Beta"
        );
        assert_eq!(
            db.sql(
                "select to_regclass('public.messages_text_search') is null\n                    and to_regclass('public.messages_search_live_body_trgm') is null",
            )
            .await?,
            "t"
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Stored text is authenticated ciphertext bound to its row and inaccessible to API roles"
    );

    // 9. DM text is available through authorized history, not raw table or published columns
    {
        assert_err_matches(
            db.actor(
                b,
                &format!("select body from public.messages where id='{first}'"),
            )
            .await,
            "permission denied",
        );
        assert_eq!(
            db.actor(
                b,
                &format!("select id from public.messages where room_id='{dm}'")
            )
            .await?,
            first
        );
        assert_eq!(
            db.actor(
                admin,
                &format!("select id from public.messages where room_id='{dm}'")
            )
            .await?,
            ""
        );
        assert_eq!(
            db.rows(b, "chat_messages", &[SqlArg::Str(dm)]).await?[0]["body"],
            "Hallo Beta"
        );
        assert_eq!(
            db.sql_json(
                "select json_agg(a.attname order by a.attnum)\n                    from pg_attribute a where a.attrelid='public.messages'::regclass\n                    and a.attnum > 0 and not a.attisdropped\n                    and has_column_privilege('authenticated', a.attrelid, a.attnum, 'select')",
            )
            .await?,
            json!(["id", "room_id"])
        );
        assert_eq!(
            db.sql(
                "select attnames::text from pg_publication_tables\n                where pubname='supabase_realtime' and schemaname='public' and tablename='messages'",
            )
            .await?,
            "{id,room_id}"
        );
        assert_eq!(
            db.sql_json(
                "select json_build_array(pubinsert,pubupdate,pubdelete,pubtruncate)\n                    from pg_publication where pubname='supabase_realtime'",
            )
            .await?,
            json!([true, true, false, false])
        );
        assert_eq!(
            db.sql_json(
                "select json_agg(schemaname||'.'||tablename order by schemaname,tablename)\n                    from pg_publication_tables where pubname='supabase_realtime'",
            )
            .await?,
            json!([
                "public.chat_members",
                "public.course_chat_activity",
                "public.message_reactions",
                "public.messages",
            ])
        );
    }
    ctx.checks += 1;
    println!(
        "PASS DM text is available through authorized history, not raw table or published columns"
    );

    // 10. Unread cursor, explicit mark and mute preferences persist server-side
    {
        let rooms = db.rows(b, "chat_rooms_list", &[]).await?;
        let dm_room = rooms
            .iter()
            .find(|x| x["id"] == dm)
            .expect("dm room present");
        assert_eq!(dm_room["unread_count"], 1);
        db.value(b, "mark_chat_read", &[SqlArg::Str(dm), SqlArg::Str(first)])
            .await?;
        let rooms_after = db.rows(b, "chat_rooms_list", &[]).await?;
        let dm_after = rooms_after
            .iter()
            .find(|x| x["id"] == dm)
            .expect("dm room present");
        assert_eq!(dm_after["unread_count"], 0);
        db.value(
            b,
            "mark_chat_read",
            &[SqlArg::Str(dm), SqlArg::Null, SqlArg::Bool(true)],
        )
        .await?;
        let muted = db.msg(a, dm, "Muted notification").await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id='{muted}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(db.rows(b, "chat_rooms_list", &[]).await?[0]["muted"], true);
    }
    ctx.checks += 1;
    println!("PASS Unread cursor, explicit mark and mute preferences persist server-side");

    // 11. Personal hiding filters direct reads, both history APIs, search and unread without changing the other member
    {
        db.value(
            b,
            "mark_chat_read",
            &[SqlArg::Str(dm), SqlArg::Null, SqlArg::Bool(false)],
        )
        .await?;
        let hidden = db.msg(a, dm, "personal hide fictional marker").await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where user_id='{b}' and kind='chat_message' and resource_id='{hidden}'"
            ))
            .await?,
            "1"
        );
        let unread_before = db
            .rows(b, "chat_rooms_list", &[])
            .await?
            .into_iter()
            .find(|x| x["id"] == dm)
            .expect("dm room")["unread_count"]
            .as_i64()
            .expect("unread_count");
        assert_err_matches_ci(
            db.value_aal(admin, "hide_chat_message", &[SqlArg::Str(&hidden)], "aal2")
                .await,
            "access denied",
        );
        db.value(b, "hide_chat_message", &[SqlArg::Str(&hidden)])
            .await?;
        db.value(b, "hide_chat_message", &[SqlArg::Str(&hidden)])
            .await?;
        let inbox: Value = serde_json::from_str(&db.value(b, "notification_inbox", &[]).await?)?;
        assert!(
            inbox["items"]
                .as_array()
                .expect("items")
                .iter()
                .any(|item| item["kind"] == "chat_message")
        );
        assert!(!serde_json::to_string(&inbox)?.contains("personal hide fictional marker"));
        assert_eq!(
            db.sql(&format!(
                "select hidden_generation from public.chat_members where room_id='{dm}' and user_id='{b}'"
            ))
            .await?,
            "1"
        );
        let unread_after = db
            .rows(b, "chat_rooms_list", &[])
            .await?
            .into_iter()
            .find(|x| x["id"] == dm)
            .expect("dm room")["unread_count"]
            .as_i64()
            .expect("unread_count");
        assert_eq!(unread_after, unread_before - 1);
        assert_eq!(
            db.rows(
                b,
                "chat_messages",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Null,
                    SqlArg::Null,
                    SqlArg::Str("personal hide fictional marker"),
                    SqlArg::Num(10),
                ],
            )
            .await?
            .len(),
            0
        );
        assert_eq!(
            db.rows(
                b,
                "chat_messages_with_mentions",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Null,
                    SqlArg::Null,
                    SqlArg::Str("personal hide fictional marker"),
                    SqlArg::Num(10),
                ],
            )
            .await?
            .len(),
            0
        );
        assert_eq!(
            db.actor(
                b,
                &format!("select count(*) from public.messages where id='{hidden}'")
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.rows(
                a,
                "chat_messages",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Null,
                    SqlArg::Null,
                    SqlArg::Str("personal hide fictional marker"),
                    SqlArg::Num(10),
                ],
            )
            .await?
            .len(),
            1
        );
        assert_err_matches_ci(
            db.actor(b, "select * from private.chat_hidden_messages")
                .await,
            "permission denied",
        );
        let first_visible_page = db
            .rows(
                b,
                "chat_messages",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Null,
                    SqlArg::Null,
                    SqlArg::Str(""),
                    SqlArg::Num(1),
                ],
            )
            .await?;
        assert_eq!(first_visible_page.len(), 1);
        assert_ne!(first_visible_page[0]["id"], hidden);
        for (kind, id) in [("account", b), ("chat_room", dm)] {
            let scope = db
                .sql_json(&format!(
                    "select private.deletion_snapshot('{kind}','{id}')"
                ))
                .await?;
            assert_eq!(scope["counts"]["private.chat_hidden_messages"], 1);
            assert!(
                !scope["blockers"]
                    .as_array()
                    .expect("blockers")
                    .iter()
                    .any(|entry| entry["kind"] == "private.chat_hidden_messages")
            );
        }
        let deletion = db
            .sql_json(&format!(
                "select private.deletion_snapshot('message','{hidden}')"
            ))
            .await?;
        assert_eq!(deletion["counts"]["private.chat_hidden_messages"], 1);
        assert!(
            !deletion["blockers"]
                .as_array()
                .expect("blockers")
                .iter()
                .any(|entry| entry["kind"] == "private.chat_hidden_messages")
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Personal hiding filters direct reads, both history APIs, search and unread without changing the other member"
    );

    // 12. Authored text is searched and pages use a stable timestamp/id cursor
    {
        db.msg(b, dm, "Search Needle <script>alert(1)</script>")
            .await?;
        let page = db
            .rows(
                a,
                "chat_messages",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Null,
                    SqlArg::Null,
                    SqlArg::Str(""),
                    SqlArg::Num(2),
                ],
            )
            .await?;
        assert_eq!(page.len(), 2);
        let last = page.last().expect("last page item");
        let last_created_at = last["created_at"].as_str().expect("created_at");
        let last_id = last["id"].as_str().expect("id");
        let older = db
            .rows(
                a,
                "chat_messages",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Str(last_created_at),
                    SqlArg::Str(last_id),
                    SqlArg::Str(""),
                    SqlArg::Num(2),
                ],
            )
            .await?;
        assert!(!older.is_empty());
        assert!(
            older
                .iter()
                .all(|x| !page.iter().any(|p| p["id"] == x["id"]))
        );
        let found = db
            .rows(
                a,
                "chat_messages",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Null,
                    SqlArg::Null,
                    SqlArg::Str("needle"),
                    SqlArg::Num(10),
                ],
            )
            .await?;
        assert_eq!(found.len(), 1);
        assert!(
            found[0]["body"]
                .as_str()
                .expect("body")
                .contains("<script>")
        );
        assert_eq!(found[0]["sender_name"], "Fictional Beta");
    }
    ctx.checks += 1;
    println!("PASS Authored text is searched and pages use a stable timestamp/id cursor");

    // 13. History applies hiding and cursor ties before limiting both normal and searched pages
    {
        let mut ids = [
            db.msg(a, dm, "Tied synthetic history match one").await?,
            db.msg(a, dm, "Tied synthetic history match two").await?,
            db.msg(a, dm, "Tied synthetic history match three").await?,
        ];
        ids.sort();
        ids.reverse();
        let ids_in = ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
        db.sql(&format!(
            "update public.messages set created_at=now() where id in ({ids_in})"
        ))
        .await?;
        db.value(b, "hide_chat_message", &[SqlArg::Str(&ids[0])])
            .await?;
        for search in ["", "Tied synthetic history match"] {
            let first_page = db
                .rows(
                    b,
                    "chat_messages_with_mentions",
                    &[
                        SqlArg::Str(dm),
                        SqlArg::Null,
                        SqlArg::Null,
                        SqlArg::Str(search),
                        SqlArg::Num(1),
                    ],
                )
                .await?;
            let first_ids: Vec<&str> = first_page
                .iter()
                .map(|m| m["id"].as_str().expect("id"))
                .collect();
            assert_eq!(first_ids, vec![ids[1].as_str()]);
            let next_page = db
                .rows(
                    b,
                    "chat_messages_with_mentions",
                    &[
                        SqlArg::Str(dm),
                        SqlArg::Str(first_page[0]["created_at"].as_str().expect("created_at")),
                        SqlArg::Str(first_page[0]["id"].as_str().expect("id")),
                        SqlArg::Str(search),
                        SqlArg::Num(1),
                    ],
                )
                .await?;
            let next_ids: Vec<&str> = next_page
                .iter()
                .map(|m| m["id"].as_str().expect("id"))
                .collect();
            assert_eq!(next_ids, vec![ids[2].as_str()]);
        }
    }
    ctx.checks += 1;
    println!(
        "PASS History applies hiding and cursor ties before limiting both normal and searched pages"
    );
    Ok(())
}

async fn run_edits_reactions_deletes_general_and_groups(
    ctx: &mut ChatCtx<'_>,
) -> Result<(), QaError> {
    let db = ctx.db;
    let a = ctx.a.as_str();
    let b = ctx.b.as_str();
    let c = ctx.c.as_str();
    let admin = ctx.admin.as_str();
    let participant = ctx.participant.as_str();
    let dm = ctx.dm.as_str();
    let key = ctx.key.as_str();
    let first = ctx.first.as_str();

    // 14. Only sender edits within15minutes; immutable original request key survives edit
    {
        assert_err_matches(
            db.value(b, "edit_message", &[SqlArg::Str(first), SqlArg::Str("No")])
                .await,
            "denied",
        );
        db.value(
            a,
            "edit_message",
            &[SqlArg::Str(first), SqlArg::Str("Corrected text")],
        )
        .await?;
        assert_eq!(
            db.msg_with_key(a, dm, "Hallo Beta", key, None).await?,
            first
        );
        let stored_revision = db
            .sql(&format!(
                "select previous_body from public.chat_message_revisions where message_id='{first}'"
            ))
            .await?;
        assert!(stored_revision.starts_with("chat-v1:"), "{stored_revision}");
        assert_ne!(stored_revision, "Hallo Beta");
        assert_err_matches(
            db.actor(
                a,
                &format!(
                    "select previous_body from public.chat_message_revisions where message_id='{first}'"
                ),
            )
            .await,
            "permission denied",
        );
        assert_err_matches(
            db.actor_with_aal(
                admin,
                "aal1",
                &format!(
                    "select previous_body from public.chat_message_revisions where message_id='{first}'"
                ),
            )
            .await,
            "permission denied",
        );
        db.sql(&format!(
            "update public.messages set created_at=now()-interval '16 minutes' where id='{first}'"
        ))
        .await?;
        assert_err_matches(
            db.value(
                a,
                "edit_message",
                &[SqlArg::Str(first), SqlArg::Str("Too late")],
            )
            .await,
            "window has closed",
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Only sender edits within15minutes; immutable original request key survives edit"
    );

    // 15. Reactions are idempotent safe allowlist aggregates with tombstone removal
    {
        db.value(
            b,
            "react_to_message",
            &[SqlArg::Str(first), SqlArg::Str("👍"), SqlArg::Bool(false)],
        )
        .await?;
        db.value(
            b,
            "react_to_message",
            &[SqlArg::Str(first), SqlArg::Str("👍"), SqlArg::Bool(false)],
        )
        .await?;
        let data = &db
            .rows(
                a,
                "chat_messages",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Null,
                    SqlArg::Null,
                    SqlArg::Str("Corrected"),
                    SqlArg::Num(10),
                ],
            )
            .await?[0];
        assert_eq!(
            data["reactions"],
            json!([{"emoji": "👍", "count": 1, "mine": false}])
        );
        db.value(
            b,
            "react_to_message",
            &[SqlArg::Str(first), SqlArg::Str("👍"), SqlArg::Bool(true)],
        )
        .await?;
        let data_after = &db
            .rows(
                a,
                "chat_messages",
                &[
                    SqlArg::Str(dm),
                    SqlArg::Null,
                    SqlArg::Null,
                    SqlArg::Str("Corrected"),
                    SqlArg::Num(10),
                ],
            )
            .await?[0];
        assert_eq!(data_after["reactions"], json!([]));
        assert_err_matches(
            db.value(
                b,
                "react_to_message",
                &[
                    SqlArg::Str(first),
                    SqlArg::Str("<img>"),
                    SqlArg::Bool(false),
                ],
            )
            .await,
            "Invalid reaction",
        );
    }
    ctx.checks += 1;
    println!("PASS Reactions are idempotent safe allowlist aggregates with tombstone removal");

    // 16. Deletes are text-free tombstones and administrator moderation cannot bypass DM privacy
    {
        assert_err_matches(
            db.value_aal(admin, "delete_message", &[SqlArg::Str(first)], "aal1")
                .await,
            "denied",
        );
        db.value(a, "delete_message", &[SqlArg::Str(first)]).await?;
        let messages = db.rows(b, "chat_messages", &[SqlArg::Str(dm)]).await?;
        let data = messages
            .iter()
            .find(|x| x["id"] == first)
            .expect("deleted message present");
        assert_eq!(data["body"], "");
        assert_eq!(data["document_id"], Value::Null);
        assert!(data["deleted_at"].as_str().is_some_and(|s| !s.is_empty()));
        assert_err_matches(
            db.value(
                b,
                "react_to_message",
                &[SqlArg::Str(first), SqlArg::Str("👍"), SqlArg::Bool(false)],
            )
            .await,
            "access denied",
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Deletes are text-free tombstones and administrator moderation cannot bypass DM privacy"
    );

    // 17. General room accepts administrators and lecturers, excludes participants and is singleton
    {
        let (id0, id1) = tokio::join!(
            db.value(a, "ensure_general_chat", &[]),
            db.value(b, "ensure_general_chat", &[]),
        );
        let general_id = id0?;
        assert_eq!(general_id, id1?);
        assert_eq!(
            db.value_aal(admin, "ensure_general_chat", &[], "aal1")
                .await?,
            general_id
        );
        assert!(
            db.rows(admin, "chat_rooms_list", &[])
                .await?
                .iter()
                .any(|room| room["id"] == general_id)
        );
        let announcement = db
            .msg(admin, &general_id, "Fictional lounge message")
            .await?;
        assert!(
            db.rows(a, "chat_messages", &[SqlArg::Str(&general_id)])
                .await?
                .iter()
                .any(|entry| entry["id"] == announcement)
        );
        assert_err_matches(
            db.value(participant, "ensure_general_chat", &[]).await,
            "Lecturer lounge access denied",
        );
        db.sql(&format!(
            "delete from public.user_roles where user_id='{b}';insert into public.user_roles(user_id,role) values('{b}','participant')"
        ))
        .await?;
        assert_err_matches(
            db.rows(b, "chat_messages", &[SqlArg::Str(&general_id)])
                .await,
            "access denied",
        );
        assert!(
            !db.rows(b, "chat_rooms_list", &[])
                .await?
                .iter()
                .any(|x| x["id"] == general_id)
        );
        db.sql(&format!(
            "delete from public.user_roles where user_id='{b}';insert into public.user_roles(user_id,role) values('{b}','lecturer')"
        ))
        .await?;
    }
    ctx.checks += 1;
    println!(
        "PASS General room accepts administrators and lecturers, excludes participants and is singleton"
    );

    // 18. Only the topic group owner manages membership; participants are excluded
    let group: String;
    {
        let members_arg = format!("{{{b}}}");
        group = db
            .value(
                a,
                "create_chat_group",
                &[SqlArg::Str("Private Topic"), SqlArg::Str(&members_arg)],
            )
            .await?;
        assert_eq!(
            db.rows(a, "chat_room_members", &[SqlArg::Str(&group)])
                .await?
                .len(),
            2
        );
        assert_err_matches(
            db.value(
                b,
                "manage_chat_member",
                &[SqlArg::Str(&group), SqlArg::Str(c), SqlArg::Bool(false)],
            )
            .await,
            "Membership management denied",
        );
        assert_err_matches(
            db.value_aal(
                admin,
                "manage_chat_member",
                &[SqlArg::Str(&group), SqlArg::Str(c), SqlArg::Bool(false)],
                "aal1",
            )
            .await,
            "denied",
        );
        assert_err_matches(
            db.value(
                a,
                "manage_chat_member",
                &[
                    SqlArg::Str(&group),
                    SqlArg::Str(participant),
                    SqlArg::Bool(false),
                ],
            )
            .await,
            "Invalid group member",
        );
        assert_err_matches(
            db.value(
                a,
                "manage_chat_member",
                &[SqlArg::Str(&group), SqlArg::Str(a), SqlArg::Bool(true)],
            )
            .await,
            "owner must remain",
        );
        db.value(
            a,
            "manage_chat_member",
            &[SqlArg::Str(&group), SqlArg::Str(c), SqlArg::Bool(false)],
        )
        .await?;
        assert_eq!(
            db.rows(c, "chat_room_members", &[SqlArg::Str(&group)])
                .await?
                .len(),
            3
        );
    }
    ctx.group = group;
    ctx.checks += 1;
    println!("PASS Only the topic group owner manages membership; participants are excluded");
    Ok(())
}

async fn run_pin_order_revocation_and_course_channels(
    ctx: &mut ChatCtx<'_>,
) -> Result<(), QaError> {
    let db = ctx.db;
    let a = ctx.a.as_str();
    let b = ctx.b.as_str();
    let c = ctx.c.as_str();
    let admin = ctx.admin.as_str();
    let participant = ctx.participant.as_str();
    let outsider = ctx.outsider.as_str();
    let dm = ctx.dm.as_str();
    let group = ctx.group.as_str();

    // 19. Pin order is personal, persists, and rejects stale concurrent moves
    {
        db.value(a, "set_chat_pin", &[SqlArg::Str(dm), SqlArg::Bool(true)])
            .await?;
        db.value(a, "set_chat_pin", &[SqlArg::Str(group), SqlArg::Bool(true)])
            .await?;
        db.value(b, "set_chat_pin", &[SqlArg::Str(dm), SqlArg::Bool(true)])
            .await?;
        let reviewed = db.value(a, "chat_pinned_rooms", &[]).await?;
        assert_eq!(reviewed, format!("{{{dm},{group}}}"));
        let move_args_1 = [
            SqlArg::Str(group),
            SqlArg::Str("up"),
            SqlArg::Str(&reviewed),
        ];
        let move_args_2 = [
            SqlArg::Str(group),
            SqlArg::Str("up"),
            SqlArg::Str(&reviewed),
        ];
        let (m1, m2) = tokio::join!(
            db.value(a, "move_chat_pin", &move_args_1),
            db.value(a, "move_chat_pin", &move_args_2),
        );
        let moves = [m1, m2];
        assert_eq!(moves.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            moves
                .iter()
                .filter(|r| matches!(r, Err(err) if err.matches("order changed")))
                .count(),
            1
        );
        assert_eq!(
            db.value(a, "chat_pinned_rooms", &[]).await?,
            format!("{{{group},{dm}}}")
        );
        assert_eq!(
            db.value(b, "chat_pinned_rooms", &[]).await?,
            format!("{{{dm}}}")
        );
        assert_err_matches_ci(
            db.value(
                b,
                "move_chat_pin",
                &[
                    SqlArg::Str(group),
                    SqlArg::Str("down"),
                    SqlArg::Str(&format!("{{{dm}}}")),
                ],
            )
            .await,
            "access denied",
        );
        assert_err_matches_ci(
            db.value(
                a,
                "move_chat_pin",
                &[
                    SqlArg::Str(group),
                    SqlArg::Str("up"),
                    SqlArg::Str(&format!("{{{group},{dm}}}")),
                ],
            )
            .await,
            "already at the edge",
        );
        db.value(
            a,
            "set_chat_pin",
            &[SqlArg::Str(group), SqlArg::Bool(false)],
        )
        .await?;
        db.value(a, "set_chat_pin", &[SqlArg::Str(dm), SqlArg::Bool(false)])
            .await?;
        db.value(b, "set_chat_pin", &[SqlArg::Str(dm), SqlArg::Bool(false)])
            .await?;
    }
    ctx.checks += 1;
    println!("PASS Pin order is personal, persists, and rejects stale concurrent moves");

    // 20. Revoked member immediately loses history/send/edit/reaction access but sees own revocation marker
    {
        let m = db.msg(b, group, "Remove me").await?;
        db.value(b, "set_chat_pin", &[SqlArg::Str(group), SqlArg::Bool(true)])
            .await?;
        assert!(db.value(b, "chat_pinned_rooms", &[]).await?.contains(group));
        db.value(
            a,
            "manage_chat_member",
            &[SqlArg::Str(group), SqlArg::Str(b), SqlArg::Bool(true)],
        )
        .await?;
        assert!(!db.value(b, "chat_pinned_rooms", &[]).await?.contains(group));
        assert_err_matches_ci(
            db.value(
                b,
                "set_chat_pin",
                &[SqlArg::Str(group), SqlArg::Bool(false)],
            )
            .await,
            "access denied",
        );
        let b_facets: Vec<Value> =
            serde_json::from_str(&db.value(b, "chat_directory_filters", &[]).await?)?;
        assert!(!b_facets.iter().any(|facet| facet["room_id"] == group));
        let a_facets: Vec<Value> =
            serde_json::from_str(&db.value(a, "chat_directory_filters", &[]).await?)?;
        assert!(
            !a_facets
                .iter()
                .any(|facet| facet["room_id"] == group && facet["facet_key"] == b)
        );
        assert_err_matches(
            db.rows(b, "chat_messages", &[SqlArg::Str(group)]).await,
            "access denied",
        );
        assert_err_matches(db.msg(b, group, "After removal").await, "access denied");
        assert_err_matches(
            db.value(b, "hide_chat_message", &[SqlArg::Str(&m)]).await,
            "access denied",
        );
        assert_err_matches(
            db.value(
                b,
                "edit_message",
                &[SqlArg::Str(&m), SqlArg::Str("After removal")],
            )
            .await,
            "denied",
        );
        assert_err_matches(
            db.value(
                b,
                "react_to_message",
                &[SqlArg::Str(&m), SqlArg::Str("👍"), SqlArg::Bool(false)],
            )
            .await,
            "access denied",
        );
        assert_eq!(
            db.actor(
                b,
                &format!("select count(*) from public.messages where room_id='{group}'")
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.actor(
                b,
                &format!(
                    "select removed_at is not null from public.chat_members where room_id='{group}'"
                )
            )
            .await?,
            "t"
        );
        assert!(
            !db.rows(b, "chat_rooms_list", &[])
                .await?
                .iter()
                .any(|x| x["id"] == group)
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Revoked member immediately loses history/send/edit/reaction access but sees own revocation marker"
    );

    // 21. Course channels require active portal members and stay separate from commercial channels
    {
        let now = jiff::Timestamp::now();
        let start_ts = now + Duration::from_secs(90 * 86_400);
        let end_ts = start_ts + Duration::from_secs(3_600);
        let start = start_ts.to_string();
        let end = end_ts.to_string();
        let payload = json!({
            "title": "Fictional participant course",
            "customer_name": "Fictional academy",
            "description": "test",
            "delivery_type": "online",
            "location": "",
            "time_zone": "Europe/Berlin",
            "status": "published",
            "amount": 400,
            "total_amount": 400,
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "terms": "test",
            "sessions": [{"starts_at": start, "ends_at": end}],
            "topic_ids": [],
        });
        let job = db
            .actor_with_aal(
                admin,
                "aal1",
                &format!(
                    "select public.create_job({}::jsonb)",
                    q(&payload.to_string())
                ),
            )
            .await?;
        let course_run = db
            .sql(&format!(
                "select course_run_id\n                 from public.jobs\n                 where id = {}",
                q(&job)
            ))
            .await?;
        let course_organisation = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id, name)\n             values ({org_q}, 'Fictional participant academy');\n            update public.course_runs\n            set organisation_id={org_q}\n            where id = {run_q}",
            org_q = q(&course_organisation),
            run_q = q(&course_run),
        ))
        .await?;
        db.actor_with_aal(
            admin,
            "aal1",
            &format!(
                "select public.set_company_premium({},true,0,'{}')",
                q(&course_organisation),
                random_uuid()
            ),
        )
        .await?;
        let members_arg = format!("{{{a},{b}}}");
        let room = db
            .value_aal(
                admin,
                "create_chat_group",
                &[
                    SqlArg::Str("Fictional course channel"),
                    SqlArg::Str(&members_arg),
                    SqlArg::Str("participant_course"),
                    SqlArg::Str(&job),
                ],
                "aal1",
            )
            .await?;
        assert!(
            db.msg(participant, &room, "Participant question")
                .await
                .is_err()
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members where room_id={} and user_id={}",
                q(&room),
                q(participant)
            ))
            .await?,
            "0"
        );
        assert!(
            db.value(participant, "create_dm", &[SqlArg::Str(outsider)])
                .await
                .is_err()
        );
        takeover_lecturer_fixtures(db, &[a], true).await?;
        let claimed = db
            .actor_json(
                a,
                &format!("select public.claim_job('{job}','{}',1)", random_uuid()),
            )
            .await?;
        assert_eq!(claimed["status"], "confirmed");
        let commercial = db
            .rows(a, "chat_rooms_list", &[])
            .await?
            .into_iter()
            .find(|x| x["job_id"] == job)
            .expect("commercial room present");
        let commercial_id = commercial["id"].as_str().expect("commercial id").to_owned();
        assert_eq!(commercial["kind"], "lecturer_course");
        assert_eq!(commercial["owner_id"], a);
        let commercial_facets: Vec<Value> =
            serde_json::from_str::<Vec<Value>>(&db.value(a, "chat_directory_filters", &[]).await?)?
                .into_iter()
                .filter(|facet| facet["room_id"] == commercial_id)
                .collect();
        assert!(
            commercial_facets
                .iter()
                .any(|facet| facet["category"] == "course" && facet["facet_key"] == course_run)
        );
        assert!(
            !commercial_facets
                .iter()
                .any(|facet| facet["category"] == "company")
        );
        let policy = db
            .actor_json(
                admin,
                "select public.save_assignment_customer_settings('on_confirmation',168,0)",
            )
            .await?;
        let disclosed_facets: Vec<Value> =
            serde_json::from_str(&db.value(a, "chat_directory_filters", &[]).await?)?;
        assert!(disclosed_facets.iter().any(|facet| {
            facet["room_id"] == commercial_id
                && facet["category"] == "company"
                && facet["facet_key"] == course_organisation
                && facet["label"] == "Fictional participant academy"
        }));
        db.actor(
            admin,
            &format!(
                "select public.save_assignment_customer_settings('scheduled',168,{})",
                policy["revision"]
            ),
        )
        .await?;
        assert!(
            db.rows(participant, "chat_messages", &[SqlArg::Str(&commercial_id)])
                .await
                .is_err()
        );
        assert_err_matches(
            db.value(
                a,
                "manage_chat_member",
                &[
                    SqlArg::Str(&commercial_id),
                    SqlArg::Str(participant),
                    SqlArg::Bool(false),
                ],
            )
            .await,
            "Invalid group member",
        );
        db.value(
            a,
            "manage_chat_member",
            &[
                SqlArg::Str(&commercial_id),
                SqlArg::Str(c),
                SqlArg::Bool(false),
            ],
        )
        .await?;
        let theirs = db.msg(c, &commercial_id, "Other staff").await?;
        let delete_target = if theirs == "never" {
            theirs
        } else {
            db.msg(a, &commercial_id, "Owner content").await?
        };
        assert_err_matches(
            db.value(c, "delete_message", &[SqlArg::Str(&delete_target)])
                .await,
            "denied",
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Course channels require active portal members and stay separate from commercial channels"
    );
    Ok(())
}

async fn run_validation_suspension_rate_limit_and_rls(
    ctx: &mut ChatCtx<'_>,
) -> Result<(), QaError> {
    let db = ctx.db;
    let a = ctx.a.as_str();
    let b = ctx.b.as_str();
    let c = ctx.c.as_str();
    let dm = ctx.dm.as_str();
    let first = ctx.first.as_str();
    let group = ctx.group.as_str();

    // 22. Invalid documents, empty text, oversized text and direct table forgery fail
    {
        assert_err_matches(
            db.msg_with_key(a, dm, "", &random_uuid(), None).await,
            "Invalid message",
        );
        assert_err_matches(db.msg(a, dm, &"x".repeat(8001)).await, "Invalid message");
        let missing_doc = random_uuid();
        assert_err_matches(
            db.msg_with_key(a, dm, "", &random_uuid(), Some(&missing_doc))
                .await,
            "Attachment is not available",
        );
        assert_err_matches(
            db.actor(
                a,
                &format!(
                    "insert into public.messages(room_id, sender_id, client_id, request_hash, body)\n                     values ('{dm}', '{b}', '{}', 'forged', 'forged')",
                    random_uuid()
                ),
            )
            .await,
            "permission denied",
        );
        assert_err_matches(
            db.actor(
                a,
                &format!("update public.chat_members set removed_at=null where room_id='{group}'"),
            )
            .await,
            "permission denied",
        );
    }
    ctx.checks += 1;
    println!("PASS Invalid documents, empty text, oversized text and direct table forgery fail");

    // 23. Suspension denies all existing-session chat access, including Realtime RLS source
    {
        db.value(c, "set_chat_pin", &[SqlArg::Str(group), SqlArg::Bool(true)])
            .await?;
        db.sql(&format!(
            "update public.profiles set active=false where id='{c}'"
        ))
        .await?;
        assert_eq!(db.value(c, "chat_pinned_rooms", &[]).await?, "{}");
        assert_err_matches_ci(
            db.value(
                c,
                "set_chat_pin",
                &[SqlArg::Str(group), SqlArg::Bool(false)],
            )
            .await,
            "access denied",
        );
        assert_eq!(
            db.rows(c, "chat_rooms_list", &[]).await?,
            Vec::<Value>::new()
        );
        assert_eq!(db.rows(c, "chat_contacts", &[]).await?, Vec::<Value>::new());
        assert_err_matches(db.msg(c, group, "suspended").await, "access denied");
        assert_err_matches(
            db.value(c, "hide_chat_message", &[SqlArg::Str(first)])
                .await,
            "access denied",
        );
        assert_eq!(
            db.actor(c, "select count(*) from public.messages").await?,
            "0"
        );
    }
    ctx.checks += 1;
    println!(
        "PASS Suspension denies all existing-session chat access, including Realtime RLS source"
    );

    // 24. Message rate limit is enforced transactionally and retries do not consume quota
    {
        let fresh = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id) values('{fresh}');insert into public.user_roles(user_id,role) values('{fresh}','lecturer')"
        ))
        .await?;
        let room = db.value(&fresh, "create_dm", &[SqlArg::Str(a)]).await?;
        let mut set = JoinSet::new();
        for _ in 0..31 {
            let db = Arc::clone(db);
            let fresh = fresh.clone();
            let room = room.clone();
            set.spawn(async move { db.msg(&fresh, &room, "Rate-limited content").await });
        }
        let mut ok_count = 0_usize;
        let mut err_count = 0_usize;
        while let Some(res) = set.join_next().await {
            let inner = res.map_err(|err| QaError::new(format!("task panicked: {err}")))?;
            if inner.is_ok() {
                ok_count += 1;
            } else {
                err_count += 1;
            }
        }
        assert_eq!(ok_count, 30);
        assert_eq!(err_count, 1);
    }
    ctx.checks += 1;
    println!(
        "PASS Message rate limit is enforced transactionally and retries do not consume quota"
    );

    // 25. Anonymous RPC execution denied and all exposed chat tables enforce RLS
    {
        assert_err_matches(
            db.sql("set role anon;select public.chat_rooms_list()")
                .await,
            "permission denied",
        );
        assert_eq!(
            db.sql(
                "select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace where n.nspname='public' and c.relkind='r' and not c.relrowsecurity",
            )
            .await?,
            "0"
        );
    }
    ctx.checks += 1;
    println!("PASS Anonymous RPC execution denied and all exposed chat tables enforce RLS");
    Ok(())
}
