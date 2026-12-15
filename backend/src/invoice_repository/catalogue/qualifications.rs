use super::*;
use crate::invoice_repository::{
    canonical::canonical, period::Cursor, records::instant, training::receipts::fingerprint,
};
mod command;
pub(super) use command::{Decision, Save, Verify, attest, save, verify};
fn limit() -> i64 {
    20
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    #[serde(default)]
    p_search: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "limit")]
    p_limit: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    p_user_id: String,
    p_topic_id: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "limit")]
    p_limit: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_user_id: String,
    p_topic_id: String,
}
fn hash_valid(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn page(mut rows: Vec<Value>, limit: i64, key: &str) -> Value {
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let cursor = if more {
        rows.last()
            .map(|r| json!({"at":r["created_at"],"id":r[key]}))
    } else {
        None
    };
    json!({"items":rows,"next_cursor":cursor,"has_more":more})
}
fn optional(row: &PgRow, key: &str) -> Result<Option<String>> {
    row.try_get::<Option<&str>, _>(key)?
        .map(instant)
        .transpose()
}
async fn teacher(db: &mut PgConnection, key: Option<&str>) -> Result<String> {
    let query = match key {
        Some(user) => {
            sqlx::query_scalar("select id::text from private.skill_people where id=$1::text::uuid")
                .bind(user)
        }
        None => sqlx::query_scalar("select id::text from private.skill_people where id=auth.uid()"),
    };
    query.fetch_optional(db).await?.ok_or(DENIED)
}
pub(super) async fn certificates(db: &mut PgConnection, p: Search) -> Result<Value> {
    let mut c = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 50)?;
    if p.p_search.chars().count() > 160 || p.p_search.contains('\0') {
        return Err(BAD);
    }
    teacher(db, None).await?;
    let term = p.p_search.to_lowercase();
    let batch_limit = if term.is_empty() {
        c.limit + 1
    } else {
        128
    };
    let mut out = Vec::new();
    // Bound each fetch independently of the size of the personal library.
    while out.len() <= c.limit as usize {
        let batch=sqlx::query("select id::text,document_id::text,original_name,sha256,version,created_at::text from private.skill_documents v
 where ($1::text is null or (v.created_at,v.id)<($1::text::timestamptz,$2::text::uuid)) order by v.created_at desc,v.id desc limit $3").bind(&c.at).bind(&c.key).bind(batch_limit).fetch_all(&mut *db).await?;
        for r in &batch {
            let name = text(r, "original_name")?;
            let hash = text(r, "sha256")?;
            if !hash_valid(hash) || (!term.is_empty() && !name.to_lowercase().contains(&term)) {
                continue;
            }
            out.push(json!({"version_id":text(r,"id")?,"document_id":text(r,"document_id")?,"name":name,"sha256":hash,"version":r.try_get::<i32,_>("version")?,"created_at":instant(text(r,"created_at")?)?}));
            if out.len() > c.limit as usize {
                break;
            }
        }
        if batch.len() < batch_limit as usize {
            break;
        }
        let last = batch.last().ok_or(INVALID)?;
        c.at = Some(instant(text(last, "created_at")?)?);
        c.key = Some(text(last, "id")?.to_owned());
    }
    Ok(page(out, c.limit, "version_id"))
}
pub(super) async fn history(db: &mut PgConnection, p: History) -> Result<Value> {
    let c = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 50)?;
    let user = teacher(db, Some(&id(&p.p_user_id)?)).await?;
    let rows=sqlx::query("select e.id::text,action,version,evidence_id::text,verified,valid_until::text,basis,e.created_at::text,actor_name from private.skill_log e where user_id=$1::text::uuid and topic_id=$2::text::uuid
 and ($3::text is null or (e.created_at,e.id)<($3::text::timestamptz,$4::text::uuid)) order by e.created_at desc,e.id desc limit $5").bind(user).bind(id(&p.p_topic_id)?).bind(c.at).bind(c.key).bind(c.limit+1).fetch_all(db).await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        out.push(json!({"id":text(r,"id")?,"action":text(r,"action")?,"version":r.try_get::<i32,_>("version")?,"evidence_id":r.try_get::<Option<&str>,_>("evidence_id")?,
 "verified":r.try_get::<Option<bool>,_>("verified")?,"valid_until":optional(r,"valid_until")?,"basis":r.try_get::<Option<&str>,_>("basis")?,
 "actor_name":r.try_get::<Option<&str>,_>("actor_name")?,"created_at":instant(text(r,"created_at")?)?}));
    }
    Ok(page(out, c.limit, "id"))
}
pub(super) async fn review(db: &mut PgConnection, p: Key) -> Result<Value> {
    let user = teacher(db, Some(&id(&p.p_user_id)?)).await?;
    record(db, &user, &id(&p.p_topic_id)?).await
}
async fn record(db: &mut PgConnection, user: &str, topic: &str) -> Result<Value> {
    let r=sqlx::query("select t.verified,t.valid_until::text,t.version,e.id::text,e.version_id::text,e.document_id::text,e.original_name,e.sha256,e.created_at::text
 from private.skill_choices t left join private.skill_proofs e using(user_id,topic_id) where t.user_id=$1::text::uuid and t.topic_id=$2::text::uuid")
 .bind(user).bind(topic).fetch_optional(db).await?.ok_or(BAD)?;
    let proof = if let Some(key) = r.try_get::<Option<&str>, _>("id")? {
        json!({"id":key,"version_id":text(&r,"version_id")?,"document_id":text(&r,"document_id")?,"name":text(&r,"original_name")?,"sha256":text(&r,"sha256")?,"created_at":instant(text(&r,"created_at")?)?})
    } else {
        Value::Null
    };
    Ok(
        json!({"user_id":user,"topic_id":topic,"verified":flag(&r,"verified")?,"valid_until":optional(&r,"valid_until")?,"version":r.try_get::<Option<i32>,_>("version")?.unwrap_or_default(),"evidence":proof}),
    )
}
