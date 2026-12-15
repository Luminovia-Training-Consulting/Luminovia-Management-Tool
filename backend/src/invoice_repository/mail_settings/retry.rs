use super::*;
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
    let failed = utc(p.p_failed_at.parse().map_err(|_| BAD)?);
    sqlx::query("select set_config('luminovia.mail_delivery',$1,true)")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    let row=sqlx::query("select state::text,finished_at is not distinct from $1::text::timestamptz as matches,attempts::int,error_code from private.mail_retry_item for update").bind(&failed).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let notice = sqlx::query(
        "select id::text,user_id::text,kind,same_occurrence from private.mail_retry_notice",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let previous:Option<bool>=sqlx::query_scalar("select actor_id is not distinct from auth.uid() and failed_at is not distinct from $1::text::timestamptz from private.mail_retry_history where request_id=$2::text::uuid").bind(&failed).bind(&request).fetch_optional(&mut *db).await?;
    if let Some(matches) = previous {
        return if matches {
            Ok(json!(key))
        } else {
            Err(CONFLICT)
        };
    }
    if row.try_get::<&str, _>("state")? != "failed"
        || !row.try_get::<bool, _>("matches")?
        || !notice.try_get::<bool, _>("same_occurrence")?
    {
        return Err(CONFLICT);
    }
    let retries = sqlx::query(
        "select outbox_id from private.mail_retry_history where outbox_id is not null limit 3",
    )
    .fetch_all(&mut *db)
    .await?;
    if retries.len() >= 3 {
        return Err(CONFLICT);
    }
    let kind = notice.try_get::<&str, _>("kind")?;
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
        matches!(
            kind,
            "academy_course_enrolled" | "course_resource_shared" | "course_attendance_updated"
        ) && opted
            && recipient.try_get::<bool, _>("release_current")?
    };
    if !preference || !current(db, notice.try_get("user_id")?, notice.try_get("id")?).await? {
        return Err(CONFLICT);
    }
    sqlx::query("insert into private.mail_retry_record(outbox_id,failed_at,actor_id,request_id,attempt_count,error_code) values($1::text::uuid,$2::text::timestamptz,auth.uid(),$3::text::uuid,$4,$5)")
 .bind(&key).bind(failed).bind(request).bind(row.try_get::<i32,_>("attempts")?).bind(row.try_get::<Option<&str>,_>("error_code")?).execute(&mut *db).await?;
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
