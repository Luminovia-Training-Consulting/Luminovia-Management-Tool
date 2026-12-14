use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    p_sender_hash: String,
    p_submission_id: String,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WebsiteForm {
    p_sender_hash: String,
    p_privacy_version: String,
    p_form: Value,
}
// The protected gateway supplies a separate ID. Public forms include the
// ID and honeypot in the body and must match the configured privacy notice.
fn normalize(
    form: &Value,
    submission: Option<&str>,
    privacy_version: Option<&str>,
) -> Result<(String, Value)> {
    use crate::website_enquiry::{JsonValue, Object, validated_input};
    let fields = form.as_object().ok_or(Invalid)?;
    let mut input = Object::new();
    for (name, value) in fields {
        if submission.is_some() && matches!(name.as_str(), "website" | "submission_id") {
            return Err(Invalid);
        }
        let field = match value {
            Value::String(s) if !s.contains('\0') => JsonValue::String(s),
            Value::Bool(v) => JsonValue::Boolean(*v),
            _ => return Err(Invalid),
        };
        input.insert(name.as_str(), field);
    }
    if let Some(id) = submission {
        input.insert("submission_id", JsonValue::String(id));
    }
    let valid =
        validated_input(&input, crate::invoice_repository::period::known_zone).ok_or(Invalid)?;
    if valid.payload.phone.chars().any(char::is_control)
        || privacy_version.is_some_and(|version| version != valid.payload.privacy_notice_version)
    {
        return Err(Invalid);
    }
    Ok((
        valid.submission.to_owned(),
        serde_json::to_value(valid.payload).map_err(|_| Unavailable)?,
    ))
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
    let (_, payload) = normalize(&p.p_payload, Some(key), None)?;
    persist_enquiry(tx, installation, sender, key, payload).await
}

pub async fn receive_website_form(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let p: WebsiteForm = arguments(body).ok_or(Invalid)?;
    if !hash(&p.p_sender_hash) {
        return Err(Invalid);
    }
    let (submission, payload) = normalize(&p.p_form, None, Some(&p.p_privacy_version))?;
    persist_enquiry(tx, installation, &p.p_sender_hash, &submission, payload).await
}

async fn persist_enquiry(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    sender: &str,
    key: &str,
    payload: Value,
) -> Result<Value> {
    let db = &mut **tx;
    scope(
        db,
        installation,
        "receive_website_enquiry",
        Some(key),
        Some(sender),
    )
    .await?;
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
        if serde_json::from_str::<Value>(&data).map_err(|_| Unavailable)? != payload {
            return Err(WorkerError::Conflict);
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
    let id: String = sqlx::query_scalar(crate::admin_activity::ENQUIRY)
        .bind(sender)
        .bind(key)
        .bind(payload.to_string())
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("insert into private.entry_worker_events(enquiry_id,action) values($1::text::uuid,'received')").bind(&id).execute(&mut *db).await?;
    sqlx::query("insert into private.entry_worker_notice(user_id,kind,resource_id) select id,'website_enquiry',$1::text::uuid from private.entry_worker_recipients on conflict do nothing")
        .bind(&id).execute(db).await?;
    Ok(json!(id))
}
