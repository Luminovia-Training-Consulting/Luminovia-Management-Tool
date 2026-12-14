use super::*;
use crate::invoice_repository::learning_notices::Notice;
use detail::{one, time};
mod attendance;
mod grades;
mod quiz;
mod resources;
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
    sqlx::query("select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
        .bind(k)
        .execute(db)
        .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, event: &str, target: &str, data: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::WS_LOCK_AUDIT)
        .bind(event)
        .bind(target)
        .bind(data.to_string())
        .execute(db)
        .await?;
    Ok(())
}
async fn lock(db: &mut PgConnection, q: &'static str) -> Result<()> {
    sqlx::query(q).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn authority(db: &mut PgConnection) -> Result<()> {
    lock(db, "select id from private.ws_lock_account for share").await?;
    sqlx::query("select role from private.ws_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.ws_lock_claims order by id for share")
        .fetch_all(db)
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
    sqlx::query("select set_config('luminovia.ws_action',$1,true),set_config('luminovia.workspace_run',$2,true)").bind(kind).bind(&run).execute(&mut *db).await?;
    lock(db, "select id from private.ws_lock_run for no key update").await?;
    lock(
        db,
        "select singleton from private.ws_lock_platform for share",
    )
    .await?;
    lock(db, "select id from private.ws_lock_company for share").await?;
    if !matches!(kind, "resource_share" | "resource_remove")
        || flag(&context(db, &run).await?, "premium")
    {
        lock(
            db,
            "select organisation_id from private.ws_lock_premium for share",
        )
        .await?;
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
    let actor = sqlx::query_scalar("select actor::text from private.ws_writer")
        .fetch_optional(&mut *db)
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
            let previous:bool=sqlx::query_scalar("select done from private.ws_edit_preparation where id=$1::text::uuid and version=$2 for update")
                .bind(&target).bind(expected).fetch_optional(&mut *db).await?.ok_or(STALE)?;
            let notice = (previous != done).then_some(Notice::Preparation(&target));
            if let Some(notice) = notice {
                notice.arm(db, run).await?;
            }
            sqlx::query(crate::activity_facts_sql::CHANGE_TASK)
                .bind(done)
                .bind(&target)
                .bind(expected)
                .bind(next_version(expected)?)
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
                sqlx::query("select id from private.ws_contact_facts where id=$1::text::uuid")
                    .bind(k)
                    .fetch_optional(&mut *db)
                    .await?
                    .ok_or(DENIED)?;
            }
            sqlx::query(crate::invoice_repository::business_activity::CREATED_WS_EDIT_SETTINGS)
                .bind(run)
                .execute(&mut *db)
                .await?;
            sqlx::query(crate::invoice_repository::business_activity::UPDATED_WS_EDIT_SETTINGS)
                .bind(&target)
                .bind(expected)
                .bind(next_version(expected)?)
                .fetch_optional(db)
                .await?
                .ok_or(STALE)?;
            target
        }
        "resource_acknowledge" => {
            let target = key(&data["id"])?;
            sqlx::query("select id from private.ws_files where id=$1::text::uuid and not hidden")
                .bind(&target)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            sqlx::query("insert into private.ws_edit_ack(resource_id,user_id) select $1::text::uuid,auth.uid() where not exists(select from private.ws_edit_ack where resource_id=$1::text::uuid)").bind(&target).execute(db).await?;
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
            let target:String=sqlx::query_scalar("insert into private.ws_edit_questions(run_id,author_id,body) values($1::text::uuid,auth.uid(),$2) returning id::text")
                .bind(run).bind(body).fetch_one(&mut *db).await?;
            Notice::Question.emit(db, &target).await?;
            Some(target)
        }
        "answer" => {
            require(change.has("staff"))?;
            let target = key(&data["id"])?;
            let answer = line(&data["answer"], 1, 4000)?;
            let previous:Option<String>=sqlx::query_scalar("select answer from private.ws_edit_questions where id=$1::text::uuid and version=$2 for update")
                .bind(&target).bind(expected).fetch_optional(&mut *db).await?.ok_or(STALE)?;
            let notice = (previous.as_deref() != Some(answer)).then_some(Notice::Answer(&target));
            if let Some(notice) = notice {
                notice.arm(db, run).await?;
            }
            sqlx::query("update private.ws_edit_questions set answer=$1,answered_by=auth.uid(),version=$4 where id=$2::text::uuid and version=$3 returning id")
                .bind(answer).bind(&target).bind(expected).bind(next_version(expected)?).fetch_optional(&mut *db).await?.ok_or(STALE)?;
            if let Some(notice) = notice {
                notice.emit(db, &target).await?;
            }
            Some(target)
        }
        "attendance_report" | "attendance_verify" => attendance::mark(db, &change).await?,
        "completion_issue" if change.has("learner") => {
            serial(db, format!("completion:{}:{}", change.run, change.actor)).await?;
            if let Some(existing) =
                sqlx::query_scalar::<_, String>("select id::text from private.ws_completion")
                    .fetch_optional(&mut *db)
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
        let (tag, query) = if feedback {
            require(self.has("learner") || self.has("client"))?;
            let observed = one(db, "select to_jsonb(d)::text from private.ws_details d").await?;
            require(
                !self.scope["ends_at"].is_null()
                    && time(&self.scope["ends_at"])? <= time(&observed["snapshot"])?,
            )?;
            (
                "course-feedback",
                "select version from private.ws_edit_feedback",
            )
        } else {
            ("course-note", "select version from private.ws_edit_notes")
        };
        serial(db, format!("{tag}:{}:{}", self.run, self.actor)).await?;
        let version = sqlx::query_scalar::<_, i32>(query)
            .fetch_optional(&mut *db)
            .await?;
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
                sqlx::query(
                    "update private.ws_edit_feedback set rating=$1,comment=$2,version=$3 where version=$4 returning version",
                )
                .bind(rating)
                .bind(comment)
                .bind(next_version(current)?)
                .bind(current)
                .fetch_optional(db)
                .await?.ok_or(STALE)?;
            } else {
                sqlx::query("insert into private.ws_edit_feedback(run_id,user_id,kind,rating,comment) values($1::text::uuid,auth.uid(),$2,$3,$4)").bind(self.run).bind(if self.has("learner"){"participant"}else{"client"}).bind(rating).bind(comment).execute(db).await?;
            }
        } else {
            let note = body(&self.data["body"], 12000)?;
            if let Some(current) = version {
                sqlx::query("update private.ws_edit_notes set body=$1,version=$2 where version=$3 returning version")
                    .bind(note)
                    .bind(next_version(current)?)
                    .bind(current)
                    .fetch_optional(db)
                    .await?.ok_or(STALE)?;
            } else {
                sqlx::query("insert into private.ws_edit_notes(run_id,user_id,body) values($1::text::uuid,auth.uid(),$2)").bind(self.run).bind(note).execute(db).await?;
            }
        }
        Ok(())
    }
}
