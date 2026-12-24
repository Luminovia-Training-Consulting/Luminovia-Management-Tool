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
pub(crate) mod batch;
mod course_dao;
pub(crate) mod global;
mod personal_dao;
pub(crate) mod schedule;
pub(crate) mod subscriptions;
pub(crate) mod window;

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
    luminovia_domain::hex::encode_lower(&Sha256::digest(value.as_bytes()))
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
mod event_dao;
pub(crate) mod personal;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ExportMyCalendarInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Export {
    p_from: String,
    p_until: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_include_private: bool,
}
pub(super) async fn export(db: &mut PgConnection, p: Export) -> Result<Value> {
    let (start, end) = range(&p.p_from, &p.p_until)?;
    let rows = dao::calendar(db, start, end, p.p_include_private).await?;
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
