//! Delivery state, intervals and decisions for the retained session record.
use super::*;
use crate::invoice_repository::ordered_rows::InvoiceRank;
use crate::invoice_repository::period::{elapsed, stamp};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_session_id: String,
}
fn own() -> String {
    "own".into()
}
fn limit() -> i64 {
    50
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct List {
    #[serde(default = "own")]
    p_scope: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "limit")]
    p_limit: i64,
}
macro_rules! projection{($filter:literal)=>{concat!("select r.id::text session_id,r.claim_id::text,r.job_id::text,r.course_run_id::text,r.title,r.display_name,r.starts_at::text,r.ends_at::text,
 r.time_zone,r.status,r.version,r.own,r.manager,r.teacher,r.member,r.claim_status,r.released_at is null active,r.draft::text,r.lecturer_id::text,
 v.id::text,v.revision,v.outcome,v.actual_start::text,v.actual_end::text,v.time_zone submission_zone,v.created_at::text,v.notes,v.correction_reason,
 exists(select from private.evidence_events e where e.submission_id=v.id and e.action='customer_confirmed') customer_confirmed,
 exists(select from private.evidence_events e where e.submission_id=v.id and e.action in ('disputed','correction_requested')) reopened
 from private.evidence_sessions r left join private.evidence_submissions v on v.id=r.latest_submission_id and v.session_id=r.id ",$filter)}}
const ITEM: &str = projection!("where r.id=$1::text::uuid");
const LIST:&str=projection!("where ($1='management' or ($1='own' and r.own) or ($1='customer' and r.member and r.status='confirmed')) and
 ($2::text is null or (r.starts_at,r.id)<($2::text::timestamptz,$3::text::uuid)) order by r.starts_at desc,r.id desc limit $4");
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, k: &str) -> Result<bool> {
    Ok(r.try_get(k)?)
}
fn optional_time(row: &PgRow, k: &str) -> Result<Option<String>> {
    row.try_get::<Option<&str>, _>(k)?.map(instant).transpose()
}
fn submission(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"id":text(r,"id")?,"revision":r.try_get::<i32,_>("revision")?,"outcome":text(r,"outcome")?,
 "actual_start":optional_time(r,"actual_start")?,"actual_end":optional_time(r,"actual_end")?,"time_zone":text(r,"submission_zone")?,
 "created_at":instant(text(r,"created_at")?)?,"notes":r.try_get::<Option<&str>,_>("notes")?,"correction_reason":r.try_get::<Option<&str>,_>("correction_reason")?}),
    )
}
fn can_edit(r: &PgRow) -> Result<bool> {
    Ok(flag(r, "own")?
        && flag(r, "teacher")?
        && matches!(
            text(r, "status")?,
            "draft" | "disputed" | "correction_requested"
        )
        && ((text(r, "claim_status")? == "confirmed" && flag(r, "active")?)
            || flag(r, "reopened")?))
}
pub(crate) const INVOICES: &str = "select claim_id::text,id::text,interim,created_at::text
 from private.evidence_invoice_items where claim_id=any($1::text[]::uuid[])";

// Resolve each claim once per page, even when it covers many sessions.
// Do not fetch invoice history on edit checks or delivery history reads.
async fn invoices(
    db: &mut PgConnection,
    sessions: &[PgRow],
) -> Result<BTreeMap<String, InvoiceRank>> {
    let mut keys = sessions
        .iter()
        .map(|r| text(r, "claim_id"))
        .collect::<Result<Vec<_>>>()?;
    let mut selected = BTreeMap::new();
    if keys.is_empty() {
        return Ok(selected);
    }
    keys.sort_unstable();
    keys.dedup();
    let mut rows = sqlx::query(INVOICES).bind(keys).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let key = text(&row, "claim_id")?;
        let rank = InvoiceRank::read(&row)?;
        if selected.get(key).is_none_or(|best| rank < *best) {
            selected.insert(key.to_owned(), rank);
        }
    }
    Ok(selected)
}
fn render(r: &PgRow, selected: &BTreeMap<String, InvoiceRank>) -> Result<Value> {
    let status = text(r, "status")?;
    let latest = r.try_get::<Option<&str>, _>("id")?.is_some();
    let submitted = latest.then(|| submission(r)).transpose()?;
    let minutes = |s: &str, e: &str| -> Result<f64> {
        Ok(elapsed(stamp(s)?, stamp(e)?) as f64 / 60_000_000.0)
    };
    let actual = match (
        r.try_get::<Option<&str>, _>("actual_start")?,
        r.try_get::<Option<&str>, _>("actual_end")?,
    ) {
        (Some(s), Some(e)) => minutes(s, e)?,
        (None, None) => 0.0,
        _ => return Err(INVALID),
    };
    let reviewed = flag(r, "customer_confirmed")?;
    let draft = r
        .try_get::<Option<&str>, _>("draft")?
        .map(serde_json::from_str::<Value>)
        .transpose()
        .map_err(|_| INVALID)?;
    Ok(
        json!({"session_id":text(r,"session_id")?,"claim_id":text(r,"claim_id")?,"job_id":text(r,"job_id")?,
 "course_run_id":r.try_get::<Option<&str>,_>("course_run_id")?,"title":text(r,"title")?,"lecturer_name":text(r,"display_name")?,
 "scheduled_start":instant(text(r,"starts_at")?)?,"scheduled_end":instant(text(r,"ends_at")?)?,"time_zone":text(r,"time_zone")?,
 "status":status,"version":r.try_get::<i32,_>("version")?,"scheduled_minutes":minutes(text(r,"starts_at")?,text(r,"ends_at")?)?,
 "actual_minutes":actual,"draft":draft,"submission":submitted,"invoice_id":selected.get(text(r,"claim_id")?).map(|rank| &rank.2),
 "can_edit":can_edit(r)?,"can_review":flag(r,"manager")?&&!flag(r,"own")?&&latest&&matches!(status,"submitted"|"confirmed"|"disputed"),
 "can_customer_confirm":flag(r,"member")?&&status=="confirmed"&&!reviewed,"customer_confirmed":reviewed}),
    )
}
async fn load(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    sqlx::query(ITEM)
        .bind(key)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn one(db: &mut PgConnection, p: Key) -> Result<Value> {
    detail(db, &id(&p.p_session_id)?).await
}
async fn detail(db: &mut PgConnection, key: &str) -> Result<Value> {
    let row = load(db, key).await?;
    let selected = invoices(db, std::slice::from_ref(&row)).await?;
    render(&row, &selected)
}
pub(super) async fn list(db: &mut PgConnection, p: List) -> Result<Value> {
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    let (manager, client): (bool, bool) =
        sqlx::query_as("select manager,client from private.evidence_actor")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    match p.p_scope.as_str() {
        "management" if !manager => return Err(DENIED),
        "customer" if !client => return Err(DENIED),
        "own" | "management" | "customer" => {}
        _ => return Err(BAD),
    }
    let mut rows = sqlx::query(LIST)
        .bind(p.p_scope)
        .bind(cursor.at)
        .bind(cursor.key)
        .bind(cursor.limit + 1)
        .fetch_all(&mut *db)
        .await?;
    let more = rows.len() > cursor.limit as usize;
    rows.truncate(cursor.limit as usize);
    let selected = invoices(db, &rows).await?;
    Ok(
        json!({"items":rows.iter().map(|row| render(row,&selected)).collect::<Result<Vec<_>>>()?,"has_more":more}),
    )
}
pub(super) mod write;
pub(super) async fn history(db: &mut PgConnection, p: Key) -> Result<Value> {
    let key = id(&p.p_session_id)?;
    load(db, &key).await?;
    let rows=bounded(sqlx::query("select id::text,revision,outcome,actual_start::text,actual_end::text,time_zone submission_zone,scheduled_start::text,scheduled_end::text,created_at::text,notes,correction_reason from private.evidence_submissions where session_id=$1::text::uuid order by revision desc limit $2").bind(&key).bind(LIMIT).fetch_all(&mut *db).await?)?;
    let mut submissions = Vec::with_capacity(rows.len());
    for r in &rows {
        let mut entry = submission(r)?;
        for k in ["scheduled_start", "scheduled_end"] {
            entry[k] = json!(instant(text(r, k)?)?)
        }
        submissions.push(entry);
    }
    let events=bounded(sqlx::query("select id::text,submission_id::text,action,created_at::text,note from private.evidence_events where session_id=$1::text::uuid order by created_at,id limit $2").bind(key).bind(LIMIT).fetch_all(db).await?)?.iter().map(|r|->Result<Value>{Ok(json!({"id":text(r,"id")?,"submission_id":text(r,"submission_id")?,"action":text(r,"action")?,"created_at":instant(text(r,"created_at")?)?,"note":r.try_get::<Option<&str>,_>("note")?}))}).collect::<Result<Vec<_>>>()?;
    Ok(json!({"submissions":submissions,"events":events}))
}
