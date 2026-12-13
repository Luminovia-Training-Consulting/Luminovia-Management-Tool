//! A reference may be public to offer viewers only after customer release.
//! Never put personal contact text or external URLs in general audit events.
use super::*;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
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
    let Some(row)=sqlx::query("select contact_name,contact_email,contact_phone,contact_description from private.dispatch_brief where job_id=$1::text::uuid")
 .bind(key).fetch_optional(db).await? else{return Ok(false)};
    for (field, _) in &FIELDS[3..7] {
        if !row.try_get::<&str, _>(*field)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}
pub(super) async fn read(db: &mut PgConnection, p: Job) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let s = dispatch::scope(db, &key).await?;
    let manager: bool = s.try_get("manager")?;
    if !s.try_get::<bool, _>("visible")? || (!manager && !s.try_get::<bool, _>("teacher")?) {
        return Err(DENIED);
    }
    let row=sqlx::query("select r.version,r.contact_visibility,b.reference_url,b.reference_label,b.reference_description,b.contact_name,b.contact_email,b.contact_phone,b.contact_description
 from private.dispatch_references r left join private.dispatch_brief b on b.job_id=r.job_id where r.job_id=$1::text::uuid")
 .bind(&key).fetch_optional(&mut *db).await?;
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
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('job-briefing-request:'||auth.uid()::text||':'||$1,0))").bind(&request).execute(&mut *db).await?;
    if let Some((job,expected,raw))=sqlx::query_as::<_,(String,i32,String)>("select job_id::text,expected_version,request_payload::text from private.dispatch_write_requests where request_id=$1::text::uuid")
 .bind(&request).fetch_optional(&mut *db).await?{
 if job!=key||expected!=p.p_expected_version||serde_json::from_str::<Value>(&raw).map_err(|_|INVALID)?!=input{return Err(BAD)}
 return read(db,Job{p_job_id:key}).await
 }
    let status: String = sqlx::query_scalar(
        "select status from private.dispatch_write_jobs where id=$1::text::uuid for update",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if status == "archived" {
        return Err(BAD);
    }
    let current: Option<i32> = sqlx::query_scalar(
        "select version from private.dispatch_write_brief where job_id=$1::text::uuid for update",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?;
    if current.unwrap_or(0) != p.p_expected_version {
        return Err(STALE);
    }
    let stmt = if current.is_some() {
        "update private.dispatch_write_brief set reference_url=$2,reference_label=$3,reference_description=$4,contact_name=$5,contact_email=$6,contact_phone=$7,contact_description=$8,contact_visibility=$9,version=$10,updated_by=auth.uid(),updated_at=clock_timestamp() where job_id=$1::text::uuid"
    } else {
        "insert into private.dispatch_write_brief(job_id,reference_url,reference_label,reference_description,contact_name,contact_email,contact_phone,contact_description,contact_visibility,version,updated_by) values ($1::text::uuid,$2,$3,$4,$5,$6,$7,$8,$9,$10,auth.uid())"
    };
    let mut query = sqlx::query(stmt).bind(&key);
    for field in fields {
        query = query.bind(field);
    }
    query.bind(saved).execute(&mut *db).await?;
    sqlx::query("insert into private.dispatch_write_requests(actor_id,request_id,job_id,expected_version,request_payload,saved_version) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4::text::jsonb,$5)")
 .bind(request).bind(&key).bind(p.p_expected_version).bind(input.to_string()).bind(saved).execute(&mut *db).await?;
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
