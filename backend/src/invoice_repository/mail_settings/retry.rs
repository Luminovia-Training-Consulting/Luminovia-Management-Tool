use super::*;
use crate::invoice_repository::period::{calendar_precision, stamp};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_delivery_id: String,
    p_failed_at: String,
    p_request_id: String,
}

fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}

// Only the outbox notice selects the recipient. Resolve that exact notice
// under the recipient's AAL1 claims, with no administrator session ID.
async fn current(db: &mut PgConnection, user: &str, notice: &str) -> Result<bool> {
    let (claims,subject):(String,Option<String>)=sqlx::query_as("select current_setting('request.jwt.claims'),current_setting('request.jwt.claim.sub',true)").fetch_one(&mut *db).await?;
    let next = json!({"sub":user,"role":"authenticated","aal":"aal1"}).to_string();
    let switch = "select set_config('request.jwt.claims',$1,true),set_config('request.jwt.claim.sub',$2,true)";
    sqlx::query(switch)
        .bind(next)
        .bind(user)
        .execute(&mut *db)
        .await?;
    let allowed = inbox::delivery_target(db, notice).await;
    sqlx::query(switch)
        .bind(claims)
        .bind(subject.unwrap_or_default())
        .execute(db)
        .await?;
    match allowed {
        Err(ReadError::Denied) => Ok(false),
        other => other,
    }
}

pub(super) async fn retry(db: &mut PgConnection, p: Input) -> Result<Value> {
    let internal = admin(db).await?;
    let key = id(&p.p_delivery_id)?;
    let request = id(&p.p_request_id)?;
    let failed = calendar_precision(p.p_failed_at.parse().map_err(|_| BAD)?)?;
    sqlx::query("select set_config('luminovia.mail_delivery',$1,true)")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    let row = sqlx::query(
        "select state::text,finished_at::text,attempts::int,error_code
         from private.mail_retry_item for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;

    // Read after locking the delivery so a concurrent retry has committed
    // its receipt before this statement takes its snapshot. The left join
    // retains the original notice even when no retry has been recorded.
    let mut history = sqlx::query(
        "select n.id::text,n.user_id::text,n.kind,n.same_occurrence,
                h.request_id::text,h.failed_at::text,h.actor_id=auth.uid() as own
         from private.mail_retry_notice n
         left join private.mail_retry_history h on h.outbox_id=n.outbox_id",
    )
    .fetch(&mut *db);
    let mut notice = None;
    let mut retries = 0usize;
    while let Some(record) = std::future::poll_fn(|cx| history.as_mut().poll_next(cx)).await {
        let record = record?;
        if let Some(previous) = record.try_get::<Option<&str>, _>("request_id")? {
            // Replaying the same operation must work even at the retry limit
            // and after the delivery has moved out of the failed state.
            if previous == request {
                return if record.try_get::<Option<bool>, _>("own")? == Some(true)
                    && stamp(record.try_get("failed_at")?)? == failed
                {
                    Ok(json!(key))
                } else {
                    Err(CONFLICT)
                };
            }
            retries += 1;
        }
        notice.get_or_insert(record);
    }
    drop(history);
    let notice = notice.ok_or(DENIED)?;
    let kind = notice.try_get::<&str, _>("kind")?;
    if !course_retry_allowed(
        row.try_get("state")?,
        notice.try_get::<Option<bool>, _>("same_occurrence")? == Some(true),
        retries,
        internal,
        kind,
    ) || row
        .try_get::<Option<&str>, _>("finished_at")?
        .map(stamp)
        .transpose()?
        != Some(failed)
    {
        return Err(CONFLICT);
    }
    let (category, field) = crate::invoice_repository::mail_worker::recipient::categories(kind);
    if internal {
        if !matches!(category, "chat" | "courses" | "events" | "reminders")
            || !matches!(field, "chat" | "job_updates" | "events" | "reminders")
        {
            return Err(CONFLICT);
        }
        sqlx::query("select set_config('luminovia.retry_category',$1,true)")
            .bind(category)
            .execute(&mut *db)
            .await?;
    }
    let recipient = sqlx::query(
        "select opted,implicit,reminders,events,job_updates,chat,release_current,
        email_choice::text,preference_version from private.mail_retry_recipient",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(CONFLICT)?;
    let opted = recipient
        .try_get::<Option<bool>, _>("opted")?
        .unwrap_or(false);
    let preference = if internal {
        // An explicit channel opt-out overrides the initial default.
        // The reader exposes a restricted default flag, never another
        // account's roles. Recheck the version before applying that flag.
        let enabled = crate::invoice_repository::mail_worker::email_enabled(
            opted,
            recipient.try_get("preference_version")?,
            recipient.try_get("implicit")?,
        );
        enabled
            && recipient.try_get::<Option<&str>, _>("email_choice")? != Some("false")
            && recipient
                .try_get::<Option<bool>, _>(field)?
                .unwrap_or_default()
    } else {
        opted && recipient.try_get::<bool, _>("release_current")?
    };
    if !preference || !current(db, notice.try_get("user_id")?, notice.try_get("id")?).await? {
        return Err(CONFLICT);
    }
    sqlx::query("insert into private.mail_retry_record(outbox_id,failed_at,actor_id,request_id,attempt_count,error_code) values($1::text::uuid,$2::text::timestamptz,auth.uid(),$3::text::uuid,$4,$5)")
 .bind(&key).bind(utc(failed)).bind(request).bind(row.try_get::<i32,_>("attempts")?).bind(row.try_get::<Option<&str>,_>("error_code")?).execute(&mut *db).await?;
    let changed=sqlx::query("update private.mail_retry_item set state='pending',attempts=0,available_at=$1::text::timestamptz,lease_token=null,lease_until=null,last_outcome=null,error_code=null,finished_at=null,academy_authorized_at=null where state='failed'").bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
    if changed.rows_affected() != 1 {
        return Err(CONFLICT);
    }
    sqlx::query(crate::admin_activity::MAIL_RETRY_AUDIT)
        .bind(&key)
        .execute(db)
        .await?;
    Ok(json!(key))
}
