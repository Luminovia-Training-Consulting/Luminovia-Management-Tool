use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    p_sender_hash: String,
    p_submission_id: String,
    p_payload: Value,
}
fn email(s: &str) -> bool {
    if !(3..=254).contains(&s.len()) || !s.is_ascii() {
        return false;
    }
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    if local.ends_with('\'')
        || local.split('.').any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'+' | b'-' | b'\''))
        })
    {
        return false;
    }
    let Some((labels, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    tld.len() >= 2
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
        && labels.split('.').all(|label| {
            label.starts_with(|c: char| c.is_ascii_alphanumeric())
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
fn validate(payload: &Value) -> Result<&str> {
    if payload.as_object().ok_or(Invalid)?.len() != 13 || payload["consent"] != true {
        return Err(Invalid);
    }
    let field = |k: &str| {
        payload[k]
            .as_str()
            .filter(|s| !s.contains('\0'))
            .ok_or(Invalid)
    };
    for (key, n) in [
        ("company_name", 200),
        ("contact_name", 120),
        ("topic", 200),
        ("message", 12000),
    ] {
        if !(1..=n).contains(&field(key)?.trim_matches(' ').chars().count()) {
            return Err(Invalid);
        }
    }
    let phone = field("phone")?;
    if !email(field("email")?)
        || phone.chars().count() > 60
        || phone.chars().any(char::is_control)
        || field("preferred_dates")?.chars().count() > 1000
        || field("duration")?.chars().count() > 200
        || !matches!(field("delivery_type")?, "online" | "onsite" | "flexible")
        || !matches!(field("locale")?, "de" | "en")
        || !(1..=120).contains(&field("privacy_notice_version")?.chars().count())
    {
        return Err(Invalid);
    }
    field("time_zone")
}
pub async fn receive_website_enquiry(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let p: Submission = arguments(body).ok_or(Invalid)?;
    let sender = &p.p_sender_hash;
    let key = &p.p_submission_id;
    if !hash(sender) {
        return Err(Invalid);
    }
    let zone = validate(&p.p_payload)?;
    let db = &mut **tx;
    scope(
        db,
        installation,
        "receive_website_enquiry",
        Some(key),
        Some(sender),
    )
    .await?;
    sqlx::query("select name from pg_catalog.pg_timezone_names where name=$1")
        .bind(zone)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Invalid)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('website-enquiry:'||$1,0))")
        .bind(sender)
        .execute(&mut *db)
        .await?;
    // Retries remain valid even after the sender reaches a rate limit.
    if let Some((id, data)) = sqlx::query_as::<_, (String, String)>(
        "select id::text,payload::text from private.entry_worker_enquiry",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        if serde_json::from_str::<Value>(&data).map_err(|_| Unavailable)? != p.p_payload {
            return Err(Invalid);
        }
        return Ok(Value::String(id));
    }
    let observed: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    let now = stamp(&observed).map_err(|_| Unavailable)?;
    let day = now
        .checked_sub(jiff::SignedDuration::from_hours(24))
        .map_err(|_| Unavailable)?;
    let minute = now
        .checked_sub(jiff::SignedDuration::from_mins(1))
        .map_err(|_| Unavailable)?;
    let history=sqlx::query_scalar::<_,String>("select received_at::text from private.entry_worker_recent e where received_at>$1::text::timestamptz order by e.received_at desc limit 100")
        .bind(day.to_string()).fetch_all(&mut *db).await?;
    if history.len() >= 100
        || history
            .get(9)
            .map(|s| stamp(s))
            .transpose()
            .map_err(|_| Unavailable)?
            .is_some_and(|t| t > minute)
    {
        return Err(WorkerError::RateLimit);
    }
    let id:String=sqlx::query_scalar("insert into private.entry_worker_enquiry(sender_hash,submission_id,payload) values($1,$2::text::uuid,$3::text::jsonb) returning id::text")
        .bind(sender).bind(key).bind(p.p_payload.to_string()).fetch_one(&mut *db).await?;
    sqlx::query("insert into private.entry_worker_events(enquiry_id,action) values($1::text::uuid,'received')").bind(&id).execute(&mut *db).await?;
    sqlx::query("insert into private.entry_worker_notice(user_id,kind,resource_id) select id,'website_enquiry',$1::text::uuid from private.entry_worker_recipients on conflict do nothing")
        .bind(&id).execute(db).await?;
    Ok(json!(id))
}
