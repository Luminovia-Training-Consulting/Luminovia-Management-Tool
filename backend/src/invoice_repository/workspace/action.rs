use super::*;
#[path = "question_dao.rs"]
mod question_dao;
use crate::invoice_repository::learning_notices::Notice;
use detail::time;
mod attendance;
pub use attendance::certificate_activity_hooks;
mod grades;
mod learning_dao;
mod quiz;
mod resources;
mod wire_read_dao;
const STALE: ReadError = ReadError::Conflict;
fn next_version(expected: i32) -> Result<i32> {
    expected.checked_add(1).ok_or(BAD)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_run_id: String,
    p_action: String,
    p_payload: Value,
    #[serde(default)]
    p_expected_version: i32,
}
struct Change<'a> {
    run: &'a str,
    kind: &'a str,
    data: &'a Value,
    expected: i32,
    scope: Value,
    actor: String,
}
fn require(valid: bool) -> Result<()> {
    if !valid {
        return Err(DENIED);
    }
    Ok(())
}
fn string(v: &Value) -> Result<&str> {
    v.as_str().ok_or(BAD)
}
fn integer(v: &Value) -> Result<i32> {
    if let Some(n) = v.as_i64() {
        return i32::try_from(n).map_err(|_| BAD);
    }
    string(v)?.parse().map_err(|_| BAD)
}
fn line(v: &Value, min: usize, max: usize) -> Result<&str> {
    let s = string(v)?.trim_matches(' ');
    if !(min..=max).contains(&s.chars().count()) {
        return Err(BAD);
    }
    Ok(s)
}
fn body(v: &Value, max: usize) -> Result<&str> {
    if v.is_null() {
        return Ok("");
    }
    let s = string(v)?;
    if s.chars().count() > max {
        return Err(BAD);
    }
    Ok(s)
}
fn key(v: &Value) -> Result<String> {
    id(string(v)?)
}
async fn serial(db: &mut PgConnection, k: String) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::key(k)
        .acquire(db)
        .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, event: &str, target: &str, data: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::WS_LOCK_AUDIT
        .record(db, event, target, &data)
        .await?;
    Ok(())
}
async fn lock(db: &mut PgConnection, q: crate::invoice_repository::row_dao::Rows) -> Result<()> {
    q.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn authority(db: &mut PgConnection) -> Result<()> {
    lock(db, crate::invoice_repository::row_dao::ws_lock_account()).await?;
    crate::invoice_repository::row_dao::ws_lock_roles()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::ws_lock_claims()
        .drain(db)
        .await?;
    Ok(())
}
pub(super) async fn execute(db: &mut PgConnection, p: Input) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let kind = p.p_action.as_str();
    let data = &p.p_payload;
    let expected = p.p_expected_version;
    if !data.is_object() || kind.contains('\0') || data.to_string().contains("\\u0000") {
        return Err(BAD);
    }
    local_context!(&mut *db,
        "ws_action" => kind,
        "workspace_run" => &run,
    )
    .await?;
    lock(db, crate::invoice_repository::row_dao::ws_lock_run()).await?;
    lock(db, crate::invoice_repository::row_dao::ws_lock_platform()).await?;
    lock(db, crate::invoice_repository::row_dao::ws_lock_company()).await?;
    if !matches!(kind, "resource_share" | "resource_remove") || super::premium(db).await? {
        lock(db, crate::invoice_repository::row_dao::ws_lock_premium()).await?;
    }
    authority(db).await?;
    let scope = context(db, &run).await?;
    require(flag(&scope, "internal") && flag(&scope, "standard"))?;
    apply(db, &run, kind, data, expected, scope).await
}

// The Academy entry point validates the action whitelist and licence tier
// before invoking the same workspace operations under its own row locks.
pub(in crate::invoice_repository) async fn apply(
    db: &mut PgConnection,
    run: &str,
    kind: &str,
    data: &Value,
    expected: i32,
    scope: Value,
) -> Result<Value> {
    let actor = crate::invoice_repository::projection_dao::ws_writer()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let change = Change {
        run,
        kind,
        data,
        expected,
        scope,
        actor,
    };
    if matches!(kind, "resource_share" | "resource_remove") {
        return resources::save(db, &change).await;
    }
    require(
        change.has("premium")
            || (!change.has("internal")
                && matches!(
                    kind,
                    "preparation_create"
                        | "preparation_toggle"
                        | "resource_acknowledge"
                        | "feedback"
                        | "notebook"
                )),
    )?;
    let target = match kind {
        "preparation_create" => {
            require(change.has("manager"))?;
            let label = line(&data["label"], 1, 300)?;
            let visible = data["client_visible"].as_bool().ok_or(BAD)?;
            Some(
                sqlx::query_scalar::<_, String>(crate::activity_facts_sql::ADD_TASK)
                    .bind(run)
                    .bind(label)
                    .bind(visible)
                    .fetch_one(db)
                    .await?,
            )
        }
        "preparation_toggle" => {
            require(change.has("staff"))?;
            let target = key(&data["id"])?;
            let done = data["done"].as_bool().ok_or(BAD)?;
            let previous = wire_read_dao::preparation(db, &target, expected)
                .await?
                .ok_or(STALE)?;
            let notice = (previous != done).then_some(Notice::Preparation(&target));
            if let Some(notice) = notice {
                notice.arm(db, run).await?;
            }
            sqlx::query(crate::activity_facts_sql::CHANGE_TASK)
                .bind(done)
                .bind(&target)
                .bind(expected)
                .bind(next_version(expected)?)
                .bind(crate::invoice_repository::period::write_time())
                .fetch_optional(&mut *db)
                .await?
                .ok_or(STALE)?;
            if let Some(notice) = notice {
                notice.emit(db, &target).await?;
            }
            Some(target)
        }
        "contact_select" => {
            require(change.has("manager"))?;
            let target = match &data["contact_id"] {
                Value::Null => None,
                x if x == "" => None,
                x => Some(key(x)?),
            };
            if let Some(k) = &target {
                crate::invoice_repository::row_dao::ws_contact_facts(k)
                    .optional(&mut *db)
                    .await?
                    .ok_or(DENIED)?;
            }
            wire_read_dao::create_settings(db, run).await?;
            if !wire_read_dao::update_settings(
                db,
                target.as_deref(),
                expected,
                next_version(expected)?,
            )
            .await?
            {
                return Err(STALE);
            }
            target
        }
        "resource_acknowledge" => {
            let target = key(&data["id"])?;
            require(wire_read_dao::file(db, &target).await?)?;
            learning_dao::acknowledge(db, &target).await?;
            Some(target)
        }
        "notebook" | "feedback" => {
            change.personal(db).await?;
            None
        }
        "question" => {
            require(change.has("staff") || change.has("learner"))?;
            let body = line(&data["body"], 1, 2000)?;
            Notice::Question.arm(db, run).await?;
            let target = wire_read_dao::insert_question(db, run, body).await?;
            Notice::Question.emit(db, &target).await?;
            Some(target)
        }
        "answer" => {
            require(change.has("staff"))?;
            let target = key(&data["id"])?;
            let answer = line(&data["answer"], 1, 4000)?;
            let previous = wire_read_dao::answer(db, &target, expected)
                .await?
                .ok_or(STALE)?;
            let notice = (previous.as_deref() != Some(answer)).then_some(Notice::Answer(&target));
            if let Some(notice) = notice {
                notice.arm(db, run).await?;
            }
            question_dao::answer(db, answer, &target, expected, next_version(expected)?)
                .await?
                .ok_or(STALE)?;
            if let Some(notice) = notice {
                notice.emit(db, &target).await?;
            }
            Some(target)
        }
        "attendance_report" | "attendance_verify" => attendance::mark(db, &change).await?,
        "completion_issue" if change.has("learner") => {
            serial(db, format!("completion:{}:{}", change.run, change.actor)).await?;
            if let Some(existing) = crate::invoice_repository::projection_dao::ws_completion()
                .scalar_optional::<String>(&mut *db)
                .await?
            {
                return Ok(json!({"id":existing}));
            }
            attendance::certificate(db, &change).await?
        }
        "completion_issue" | "completion_revoke" => attendance::certificate(db, &change).await?,
        "quiz_config" => {
            quiz::configure(db, &change).await?;
            None
        }
        "quiz_attempt" => return quiz::submit(db, &change).await,
        "gradebook_policy" | "gradebook_publish" | "gradebook_correct" => {
            return grades::execute(db, &change).await;
        }
        _ => return Err(BAD),
    };
    Ok(json!({"id":target,"saved":true}))
}
impl Change<'_> {
    fn has(&self, k: &str) -> bool {
        flag(&self.scope, k)
    }
    async fn personal(&self, db: &mut PgConnection) -> Result<()> {
        let feedback = self.kind == "feedback";
        let tag = if feedback {
            require(self.has("learner") || self.has("client"))?;
            let observed = jiff::Timestamp::now();
            require(!self.scope["ends_at"].is_null() && time(&self.scope["ends_at"])? <= observed)?;
            "course-feedback"
        } else {
            "course-note"
        };
        serial(db, format!("{tag}:{}:{}", self.run, self.actor)).await?;
        let version = wire_read_dao::version(db, feedback).await?;
        if version.unwrap_or_default() != self.expected {
            return Err(STALE);
        }
        if feedback {
            let comment = body(&self.data["comment"], 2000)?;
            let rating = integer(&self.data["rating"])?;
            if !(1..=5).contains(&rating) {
                return Err(BAD);
            }
            if let Some(current) = version {
                if !wire_read_dao::update_feedback(
                    db,
                    rating,
                    comment,
                    next_version(current)?,
                    current,
                )
                .await?
                {
                    return Err(STALE);
                }
            } else {
                wire_read_dao::insert_feedback(
                    db,
                    self.run,
                    if self.has("learner") {
                        "participant"
                    } else {
                        "client"
                    },
                    rating,
                    comment,
                )
                .await?;
            }
        } else {
            let note = body(&self.data["body"], 12000)?;
            if let Some(current) = version {
                if !wire_read_dao::update_note(db, note, next_version(current)?, current).await? {
                    return Err(STALE);
                }
            } else {
                wire_read_dao::insert_note(db, self.run, note).await?;
            }
        }
        Ok(())
    }
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn created_ws_edit_settings_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;

    static SQL: LazyLock<String> = LazyLock::new(wire_read_dao::create_settings_sql);
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> = LazyLock::new(|| {
        [(
            "private.course_workspace_settings",
            "run_id",
            "all",
            &*COMMANDS,
        )]
    });
    &*HOOKS
}

pub fn updated_ws_edit_settings_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;

    static SQL: LazyLock<String> = LazyLock::new(wire_read_dao::update_settings_sql);
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> = LazyLock::new(|| {
        [(
            "private.course_workspace_settings",
            "run_id",
            "all",
            &*COMMANDS,
        )]
    });
    &*HOOKS
}
