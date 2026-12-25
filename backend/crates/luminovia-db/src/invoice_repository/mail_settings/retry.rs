use super::*;
use crate::invoice_repository::period::{calendar_precision, stamp};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RetryCourseMailDeliveryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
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
    use sqlx::Connection as _;
    let (claims, subject) = crate::invoice_repository::context_dao::claims(db).await?;
    let next = json!({"sub":user,"role":"authenticated","aal":"aal1"}).to_string();
    let mut savepoint = db.begin().await?;
    let allowed = async {
        local_context!(
            &mut *savepoint,
            "request.jwt.claims" => @fixed: next,
            "request.jwt.claim.sub" => @fixed: user
        )
        .await?;
        inbox::delivery_target(&mut savepoint, notice).await
    }
    .await;
    match allowed {
        Ok(value) => {
            savepoint.commit().await?;
            local_context!(
                db,
                "request.jwt.claims" => @fixed: claims,
                "request.jwt.claim.sub" => @fixed: subject.unwrap_or_default()
            )
            .await?;
            Ok(value)
        }
        Err(ReadError::Denied) => {
            savepoint.rollback().await?;
            Ok(false)
        }
        Err(err) => {
            let _ = savepoint.rollback().await;
            Err(err)
        }
    }
}

pub(super) async fn retry(db: &mut PgConnection, p: Input) -> Result<Value> {
    let internal = admin(db).await?;
    let key = id(&p.p_delivery_id)?;
    let request = id(&p.p_request_id)?;
    let failed = calendar_precision(p.p_failed_at.parse().map_err(|_| BAD)?)?;
    local_context!(&mut *db, "mail_delivery" => &key).await?;
    let row = crate::invoice_repository::projection_dao::mail_retry_item()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;

    // Read after locking the delivery so a concurrent retry has committed
    // its receipt before this statement takes its snapshot. The left join
    // retains the original notice even when no retry has been recorded.
    let mut history = dao::history(db);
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
        local_context!(&mut *db, "retry_category" => category).await?;
    }
    let recipient = crate::invoice_repository::projection_dao::mail_retry_recipient()
        .row_optional(&mut *db)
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
    crate::invoice_repository::insert_dao::mail_retry_record(
        &mut *db,
        &key,
        utc(failed),
        request,
        row.try_get::<i32, _>("attempts")?,
        row.try_get::<Option<&str>, _>("error_code")?,
    )
    .await?;
    let changed = crate::invoice_repository::mutation_dao::update_mail_retry_item(
        &mut *db,
        jiff::Timestamp::now().to_string(),
    )
    .await?;
    if changed.rows_affected() != 1 {
        return Err(CONFLICT);
    }
    crate::storage::emit_pg_notify(&mut *db, "luminovia_mail_queue", "retry").await?;
    crate::invoice_repository::journal_dao::mail_retry_audit(db, &key).await?;
    Ok(json!(key))
}
