use super::{BTreeMap, Course, PgRow, ReadError, Row, Value, json};

pub(in crate::invoice_repository::training) fn secure_url(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    if s.chars().count() > 2000
        || s.chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\\'))
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some((host, port)) = authority.split_once(':') {
        if port.len() > 5
            || !port.bytes().all(|b| b.is_ascii_digit())
            || !port.parse::<u16>().is_ok_and(|p| p > 0)
        {
            return false;
        }
        host
    } else {
        authority
    };
    host.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
}
pub(super) fn reachable(name: &str, email: &str, phone: &str) -> bool {
    if name.trim_matches(' ').is_empty() {
        return false;
    }
    if !email.contains('\\')
        && !email.chars().any(char::is_whitespace)
        && let Some((local, domain)) = email.split_once('@')
        && !local.is_empty()
        && !domain.contains('@')
        && domain.len() > 2
        && domain.as_bytes()[1..domain.len() - 1].contains(&b'.')
    {
        return true;
    }
    if !(3..=50).contains(&phone.len()) {
        return false;
    }
    let digits: String = phone.chars().filter(|c| !" ()./-".contains(*c)).collect();
    let number = digits.strip_prefix('+').unwrap_or(&digits);
    (3..=20).contains(&number.len()) && number.bytes().all(|c| c.is_ascii_digit())
}
pub(in crate::invoice_repository::training) fn complete(config: &Value) -> bool {
    let mode = config["mode"].as_str();
    (!matches!(mode, Some("onsite" | "hybrid")) || config["venue"].is_object())
        && (!matches!(mode, Some("online" | "hybrid"))
            || config["meeting_platform"] == "company"
            || config["meeting_url"].as_str().is_some_and(secure_url))
}
pub(in crate::invoice_repository::training) fn parse(raw: &str) -> Result<Value, ReadError> {
    let value: Value = serde_json::from_str(raw).map_err(|_| ReadError::Invalid)?;
    if value.is_object() {
        Ok(value)
    } else {
        Err(ReadError::Invalid)
    }
}
pub(super) fn snapshot(
    settings: &PgRow,
    course: &Course,
    overrides: &BTreeMap<String, String>,
) -> Result<Value, ReadError> {
    let value = |key: &str| settings.try_get::<Option<&str>, _>(key);
    let venue = value("venue")?;
    let company = settings
        .try_get::<Option<bool>, _>("company_platform")?
        .unwrap_or_default();
    let link = value("url")?.unwrap_or_default();
    let custom = value("meeting_url")?.unwrap_or_default();
    let mode: &str = settings.try_get("delivery_type")?;
    let mut sessions = vec![];
    let ready = if let Some(raw) = value("defaults")? {
        let defaults = parse(raw)?;
        let enabled = settings.try_get::<bool, _>("overrides_enabled")?;
        let mut valid = true;
        for id in course.slots.keys() {
            let config = effective(
                &defaults,
                overrides.get(id).map(String::as_str),
                enabled,
                company,
            )?;
            valid &= complete(&config);
            sessions.push(json!([id, config]));
        }
        valid
    } else if mode == "online" {
        company || secure_url(custom) || secure_url(link) || venue.is_some_and(secure_url)
    } else {
        venue.is_some_and(|s| !s.trim_matches(' ').is_empty())
    };
    Ok(
        json!({"zone":settings.try_get::<&str,_>("time_zone")?,"mode":mode,"venue":venue,
 "readiness_link":custom,"meeting_link":link,"company_platform":company,"ready":ready,"sessions":sessions}),
    )
}
pub(super) use crate::invoice_repository::canonical::canonical;
pub(in crate::invoice_repository::training) fn effective(
    defaults: &Value,
    overrides: Option<&str>,
    enabled: bool,
    company: bool,
) -> Result<Value, ReadError> {
    let mut config = defaults.clone();
    let obj = config.as_object_mut().ok_or(ReadError::Invalid)?;
    if enabled && let Some(text) = overrides {
        let Value::Object(fields) = parse(text)? else {
            return Err(ReadError::Invalid);
        };
        obj.extend(fields);
    }
    if company {
        for key in ["meeting_url", "meeting_id", "meeting_access"] {
            obj.remove(key);
        }
        obj.insert("meeting_platform".into(), json!("company"));
    }
    Ok(config)
}
