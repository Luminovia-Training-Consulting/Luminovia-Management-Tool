use super::{
    super::{
        canonical::canonical, links::secure_url, parse_uuid_bytes, period::stamp, records::instant,
    },
    availability::moment,
    *,
};
use jiff::{SignedDuration, tz::TimeZone};
use sha2::{Digest, Sha256};
use sqlx::postgres::PgRow;
pub(super) mod batch;
mod course_dao;
pub(super) mod global;
mod personal_dao;
pub(super) mod schedule;
pub(super) mod subscriptions;
pub(super) mod window;

const DENIED: ReadError = ReadError::Denied;
fn key(id: &str) -> Result<String> {
    parse_uuid_bytes(id).map_err(|_| BAD)?;
    Ok(id.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, name: &str) -> Result<&'a str> {
    Ok(r.try_get(name)?)
}
fn date(r: &PgRow, key: &str) -> Result<Option<String>> {
    r.try_get::<Option<&str>, _>(key)?.map(instant).transpose()
}
fn digest(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}
fn span(start: &str, end: &str) -> Result<(Timestamp, Timestamp)> {
    let (a, b) = (moment(start)?, moment(end)?);
    if b <= a || a.as_nanosecond() % 1000 != 0 || b.as_nanosecond() % 1000 != 0 {
        return Err(BAD);
    }
    Ok((a, b))
}
fn range(start: &str, end: &str) -> Result<(String, String)> {
    let (a, b) = span(start, end)?;
    if b.as_microsecond() - a.as_microsecond() > 93 * 86400 * 1000000i64 {
        return Err(BAD);
    }
    Ok((utc(a), utc(b)))
}
fn zone(name: &str) -> Result<()> {
    if name.len() > 100 || TimeZone::get(name).is_err() {
        return Err(BAD);
    }
    Ok(())
}
pub(super) mod personal;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Export {
    p_from: String,
    p_until: String,
    #[serde(default)]
    p_include_private: bool,
}
pub(super) async fn export(db: &mut PgConnection, p: Export) -> Result<Value> {
    let (start, end) = range(&p.p_from, &p.p_until)?;
    let rows=sqlx::query("select id::text,title,kind,starts_at::text,ends_at::text,time_zone from (
 select id,title,'assignment' as kind,starts_at,ends_at,time_zone from private.planner_assigned
 union all select id,title,'private',starts_at,ends_at,time_zone from private.planner_personal where $3
 ) e where e.starts_at<$2::text::timestamptz and e.ends_at>$1::text::timestamptz
 order by e.starts_at,e.id limit 501")
 .bind(start).bind(end).bind(p.p_include_private).fetch_all(db).await?;
    if rows.len() > 500 {
        return Err(BAD);
    }
    let mut events = vec![];
    for r in rows {
        events.push(json!({"id":text(&r,"id")?,"title":text(&r,"title")?,"kind":text(&r,"kind")?,
 "starts_at":date(&r,"starts_at")?,"ends_at":date(&r,"ends_at")?,"time_zone":text(&r,"time_zone")?}));
    }
    Ok(Value::Array(events))
}
