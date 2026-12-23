//! A reference may be public to offer viewers only after customer release.
//! Never put personal contact text or external URLs in general audit events.
use super::*;
#[path = "briefing/dao.rs"]
mod dao;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveJobBriefingInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_job_id: String,
    p_request_id: String,
    p_expected_version: i32,
    p_payload: BTreeMap<String, String>,
}
const FIELDS: [(&str, usize); 8] = [
    ("reference_url", 2048),
    ("reference_label", 120),
    ("reference_description", 4000),
    ("contact_name", 120),
    ("contact_email", 254),
    ("contact_phone", 50),
    ("contact_description", 2000),
    ("contact_visibility", 13),
];
fn web_url(url: &str) -> bool {
    if url.is_empty() {
        return true;
    }
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '\u{feff}'))
    {
        return false;
    }
    let Some((scheme, tail)) = url.split_once("://") else {
        return false;
    };
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")) {
        return false;
    }
    let authority = tail.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some((host, port)) = authority
        .rsplit_once(':')
        .filter(|_| !authority.ends_with(']'))
    {
        if port.len() > 5
            || !port.bytes().all(|b| b.is_ascii_digit())
            || !port.parse::<u16>().is_ok_and(|v| v > 0)
        {
            return false;
        }
        host
    } else {
        authority
    };
    if let Some(ip) = host.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return !ip.contains('.') && ip.parse::<std::net::Ipv6Addr>().is_ok();
    }
    let last = host.rsplit('.').next().unwrap_or_default();
    if last.bytes().all(|b| b.is_ascii_digit())
        || last
            .to_ascii_lowercase()
            .strip_prefix("0x")
            .is_some_and(|s| s.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return host.parse::<std::net::Ipv4Addr>().is_ok();
    }
    host.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}
fn valid_email(email: &str) -> bool {
    if email.is_empty() {
        return true;
    }
    if email.chars().any(|c| c.is_whitespace() || c == '\u{feff}') {
        return false;
    }
    let Some((a, b)) = email.split_once('@') else {
        return false;
    };
    !a.is_empty() && !b.contains('@') && b.len() > 2 && b.as_bytes()[1..b.len() - 1].contains(&b'.')
}
fn validate(data: &BTreeMap<String, String>) -> Result<[&str; 8]> {
    for (key, value) in data {
        let (_, limit) = FIELDS.iter().find(|(k, _)| *k == key).ok_or(BAD)?;
        if value.chars().count() > *limit || value.contains('\0') {
            return Err(BAD);
        }
    }
    let fields = FIELDS.map(|(key, _)| {
        if key == "contact_visibility" {
            data.get(key).map(String::as_str).unwrap_or("after_claim")
        } else {
            data.get(key)
                .map(|v| v.trim_matches(' '))
                .unwrap_or_default()
        }
    });
    if !matches!(fields[7], "after_claim" | "offer_viewers")
        || [1, 3, 4, 5]
            .iter()
            .any(|i| fields[*i].chars().any(char::is_control))
        || !valid_email(fields[4])
        || !web_url(fields[0])
    {
        return Err(BAD);
    }
    Ok(fields)
}

pub(super) async fn custom(db: &mut PgConnection, key: &str) -> Result<bool> {
    dao::custom(db, key).await
}
pub(super) async fn read(db: &mut PgConnection, p: Job) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let s = dispatch::scope(db, &key).await?;
    let manager: bool = s.try_get("manager")?;
    if !s.try_get::<bool, _>("visible")? || (!manager && !s.try_get::<bool, _>("teacher")?) {
        return Err(DENIED);
    }
    let row = dao::read(db, &key).await?;
    let mut values = [""; 7];
    let mut version = 0;
    let mut visibility = "after_claim";
    if let Some(r) = &row {
        version = r.try_get::<i32, _>("version")?;
        visibility = r.try_get("contact_visibility")?;
        for (value, (field, _)) in values.iter_mut().zip(FIELDS) {
            *value = r.try_get::<Option<&str>, _>(field)?.unwrap_or_default();
        }
    }
    let assigned = s.try_get::<bool, _>("assigned")?;
    let has = values[3..].iter().any(|v| !v.is_empty());
    let visible = has && (manager || assigned || visibility == "offer_viewers");
    if !visible {
        values[3..].fill("")
    }
    let fallback = if !has && s.try_get::<bool, _>("released")? && (manager || assigned) {
        dispatch::contact(db, &key, &s, s.try_get("organisation_id")?, false).await?
    } else {
        Value::Null
    };
    let mut result = json!({"version":version,"contact_visibility":visibility,"has_contact":has,"contact_visible":visible,"can_manage":manager,
 "can_edit":manager&&s.try_get::<&str,_>("status")?!="archived","fallback_contact":fallback});
    for ((key, _), v) in FIELDS.iter().zip(values) {
        result[*key] = json!(v)
    }
    Ok(result)
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let key = id(&p.p_job_id)?;
    let request = id(&p.p_request_id)?;
    let fields = validate(&p.p_payload)?;
    if p.p_expected_version < 0 {
        return Err(BAD);
    }
    let saved = p.p_expected_version.checked_add(1).ok_or(BAD)?;
    let input = json!(p.p_payload);
    dao::lock_request(db, &request).await?;
    if let Some((job, expected, raw)) = dao::request(db, &request).await? {
        if job != key
            || expected != p.p_expected_version
            || serde_json::from_str::<Value>(&raw).map_err(|_| INVALID)? != input
        {
            return Err(BAD);
        }
        return read(db, Job { p_job_id: key }).await;
    }
    let status = dao::status(db, &key).await?.ok_or(DENIED)?;
    if status == "archived" {
        return Err(BAD);
    }
    let current = dao::version(db, &key).await?;
    if current.unwrap_or(0) != p.p_expected_version {
        return Err(STALE);
    }
    dao::write(db, &key, current.is_some(), fields, saved).await?;
    dao::record_request(db, &request, &key, p.p_expected_version, &input, saved).await?;
    dispatch::audit(
        db,
        &key,
        "job.briefing.saved",
        json!({"version":saved,"has_reference":fields[..3].iter().any(|s|!s.is_empty()),
 "has_contact":fields[3..7].iter().any(|s|!s.is_empty()),"contact_visibility":fields[7]}),
    )
    .await?;
    read(db, Job { p_job_id: key }).await
}
