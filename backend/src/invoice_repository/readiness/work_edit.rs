//! Reuse a single command for manual tasks and training escalations.
//! A retry must reproduce the original payload, even after subsequent edits.
use super::super::work;
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_id: Option<String>,
    p_payload: Value,
    p_expected_version: i32,
    p_client_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    title: String,
    description: String,
    state: String,
    due_at: Value,
    time_zone: String,
    scope: String,
    assignee_id: String,
    source_message_id: Value,
}
impl Save {
    pub(super) fn new(payload: Value) -> Result<Self> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| ReadError::Unavailable)?;
        bytes[6] = (bytes[6] & 15) | 64;
        bytes[8] = (bytes[8] & 63) | 128;
        let hex = format!("{:032x}", u128::from_be_bytes(bytes));
        let key = format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        );
        Ok(Self {
            p_id: None,
            p_payload: payload,
            p_expected_version: 0,
            p_client_id: Some(key),
        })
    }
}
async fn one(db: &mut PgConnection, key: &str) -> Result<Value> {
    work::task_json(
        sqlx::query(work::ONE_TASK)
            .bind(key)
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?,
    )
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let f: Fields = serde_json::from_value(p.p_payload.clone()).map_err(|_| BAD)?;
    let title = f.title.trim();
    if !(1..=200).contains(&title.chars().count())
        || f.description.chars().count() > 8000
        || !matches!(f.state.as_str(), "open" | "doing" | "done" | "cancelled")
        || !matches!(f.scope.as_str(), "private" | "operations")
        || TimeZone::get(&f.time_zone).is_err()
        || f.due_at == ""
    {
        return Err(BAD);
    }
    let due = time(&f.due_at)?;
    if due.is_some_and(|x| !(946684800..4133980800).contains(&x.as_second())) {
        return Err(BAD);
    }
    let target = id(&f.assignee_id)?;
    let source = if f.source_message_id.is_null() {
        None
    } else {
        Some(id(f.source_message_id.as_str().ok_or(BAD)?)?)
    };
    let (me, manager, staff): (String, bool, bool) =
        sqlx::query_as("select id::text,jobs,staff from private.work_actor")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if f.scope == "private" {
        if target != me {
            return Err(DENIED);
        }
        if let Some(key) = &source {
            sqlx::query("select id from private.work_edit_sources where id=$1::text::uuid")
                .bind(key)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
    } else {
        if !staff || source.is_some() {
            return Err(DENIED);
        }
        sqlx::query("select id from private.work_edit_people where id=$1::text::uuid")
            .bind(&target)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.work_edit_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let key: String;
    let mut before = None;
    if let Some(key_arg) = p.p_id {
        key = id(&key_arg)?;
        sqlx::query("select id from private.work_edit_tasks where id=$1::text::uuid for update")
            .bind(&key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let current = one(db, &key).await?;
        if current["version"] != p.p_expected_version {
            return Err(STALE);
        }
        if current["source_message_id"] != json!(source) {
            return Err(BAD);
        }
        if (current["scope"] == "private" && f.scope == "operations")
            || (!manager
                && (current["assignee_id"] != target
                    || current["scope"] != f.scope
                    || (current["creator_id"] != me
                        && (current["title"] != f.title
                            || current["description"] != f.description
                            || time(&current["due_at"])? != due
                            || current["time_zone"] != f.time_zone))))
        {
            return Err(DENIED);
        }
        let version = p.p_expected_version.checked_add(1).ok_or(STALE)?;
        sqlx::query("update private.work_edit_tasks set title=$1,description=$2,state=$3,due_at=$4::text::timestamptz,time_zone=$5,scope=$6,assignee_id=$7::text::uuid,version=$8,updated_at=$9::text::timestamptz where id=$10::text::uuid returning id")
 .bind(title).bind(f.description).bind(f.state).bind(due.map(utc)).bind(f.time_zone).bind(f.scope).bind(&target).bind(version).bind(utc(Timestamp::now())).bind(&key).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        before = Some(current);
    } else {
        if p.p_expected_version != 0 {
            return Err(BAD);
        }
        let client = id(p.p_client_id.as_deref().ok_or(BAD)?)?;
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("task:{me}"))
            .execute(&mut *db)
            .await?;
        if let Some((existing,request))=sqlx::query_as::<_,(String,String)>("select id::text,request_payload::text from private.work_edit_tasks where creator_id=auth.uid() and client_id=$1::text::uuid").bind(&client).fetch_optional(&mut *db).await?{
 if decode(&request)?!=p.p_payload{return Err(BAD)}
 return one(db,&existing).await
 }
        if f.scope == "operations" && !manager {
            return Err(DENIED);
        }
        if sqlx::query("select id from private.work_edit_tasks where creator_id=auth.uid() offset 4999 limit 1").fetch_optional(&mut *db).await?.is_some(){return Err(ReadError::TooLarge)}
        key=sqlx::query_scalar("insert into private.work_edit_tasks(creator_id,assignee_id,scope,title,description,state,due_at,time_zone,source_message_id,client_id,request_payload) values(auth.uid(),$1::text::uuid,$2,$3,$4,$5,$6::text::timestamptz,$7,$8::text::uuid,$9::text::uuid,$10::text::jsonb) returning id::text")
 .bind(&target).bind(f.scope).bind(title).bind(f.description).bind(f.state).bind(due.map(utc)).bind(f.time_zone).bind(source).bind(client).bind(p.p_payload.to_string()).fetch_one(&mut *db).await?;
    }
    let result = one(db, &key).await?;
    sqlx::query("insert into private.work_edit_history(task_id,actor_id,before_state,after_state) values($1::text::uuid,auth.uid(),$2::text::jsonb,$3::text::jsonb)").bind(&key).bind(before.as_ref().map(Value::to_string)).bind(result.to_string()).execute(&mut *db).await?;
    if target != me && before.as_ref().is_none_or(|o| o["assignee_id"] != target) {
        let changed=sqlx::query("update private.work_edit_notice set created_at=$3::text::timestamptz,read_at=null where user_id=$1::text::uuid and resource_id=$2::text::uuid").bind(&target).bind(&key).bind(utc(Timestamp::now())).execute(&mut *db).await?;
        if changed.rows_affected() == 0 {
            sqlx::query("insert into private.work_edit_notice(user_id,kind,resource_id) values($1::text::uuid,'task_assigned',$2::text::uuid)").bind(target).bind(&key).execute(db).await?;
        }
    }
    Ok(result)
}
