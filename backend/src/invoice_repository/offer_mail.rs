//! Publication is finalized by the caller after all schedule and audience
//! changes. All work here belongs to that same signed writing transaction.
use super::{
    ReadError, notice_policy,
    period::{bounded, stamp},
};
use jiff::Timestamp;
use sqlx::{PgConnection, Row};

type Result<T> = std::result::Result<T, ReadError>;

fn future(value: &str, at: Timestamp) -> Result<bool> {
    match value {
        "infinity" => Ok(true),
        "-infinity" => Ok(false),
        _ => Ok(stamp(value)? > at),
    }
}

// A slot must link to the same course session with exactly the same instants.
// The full join also exposes plan sessions with no job slot. Multiple slots
// referencing the same exact session have the same coverage as one slot.
async fn complete(db: &mut PgConnection, job: &str) -> Result<bool> {
    let scope: Option<String> = sqlx::query_scalar(
        "select nullif(current_setting('luminovia.published_job',true),'')::uuid::text",
    )
    .fetch_one(&mut *db)
    .await?;
    if scope.as_deref() != Some(job) {
        return Err(ReadError::Denied);
    }
    let mut rows = sqlx::query(
        "select j.urgent_reopened_at is not null urgent,j.claim_deadline::text deadline,
 schedule.starts_at::text starts_at,schedule.ends_at::text ends_at,
 schedule.plan_start::text plan_start,schedule.plan_end::text plan_end
 from private.offer_mail_job j left join (
 select s.starts_at,s.ends_at,p.starts_at as plan_start,p.ends_at as plan_end from private.offer_mail_slots s
 full join private.offer_mail_plan p on p.id=s.course_session_id
 ) schedule on true",
    )
    .fetch(&mut *db);
    let mut observed = None;
    let mut valid = true;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        // Keep draining the stream after rejection so the connection can be
        // reused by the publication transaction.
        if !valid {
            continue;
        }
        let at = if let Some(at) = observed {
            at
        } else {
            let at = jiff::Timestamp::now();
            if row.try_get::<bool, _>("urgent")? {
                valid = false;
                continue;
            }
            if let Some(deadline) = row.try_get::<Option<&str>, _>("deadline")?
                && !future(deadline, at)?
            {
                valid = false;
                continue;
            }
            observed = Some(at);
            at
        };
        let Some(start) = row.try_get::<Option<&str>, _>("starts_at")? else {
            valid = false;
            continue;
        };
        // Both sides use the same timestamptz wire format in this statement.
        // Match the referenced session, never another one at the same time.
        let end = row.try_get::<Option<&str>, _>("ends_at")?;
        if end.is_none()
            || row.try_get::<Option<&str>, _>("plan_start")? != Some(start)
            || row.try_get::<Option<&str>, _>("plan_end")? != end
            || !future(start, at)?
        {
            valid = false;
        }
    }
    Ok(valid && observed.is_some())
}

pub(super) async fn publish(db: &mut PgConnection, job: &str) -> Result<()> {
    if !complete(db, job).await? {
        return Ok(());
    }
    let added = sqlx::query(
        "insert into private.offer_mail_publication(job_id,portal_notice)
 values($1::text::uuid,true) on conflict do nothing",
    )
    .bind(job)
    .execute(&mut *db)
    .await?;
    if added.rows_affected() == 0 {
        return Ok(());
    }
    let users =
        notice_policy::recipients(db, "published", "course_offer_published", job, &[]).await?;
    if !users.is_empty() {
        // The ordinary push hook stays in force. Only this
        // special publication path queues the personalised email.
        let fresh = bounded(
            sqlx::query_scalar::<_, String>(
                "insert into private.offer_mail_notices(user_id,kind,resource_id)
 select user_id,kind,resource_id from private.np_selected where kind='course_offer_published' and resource_id=$1::text::uuid
 on conflict do nothing returning id::text",
            )
            .bind(job)
            .fetch_all(&mut *db)
            .await?,
        )?;
        for batch in fresh.chunks(512) {
            enqueue(db, batch).await?;
        }
    }
    sqlx::query("select set_config('luminovia.offer_mail_ids','',true)")
        .execute(&mut *db)
        .await?;
    notice_policy::finish(db).await?;
    Ok(())
}

async fn enqueue(db: &mut PgConnection, batch: &[String]) -> Result<()> {
    sqlx::query("select set_config('luminovia.offer_mail_ids',$1,true)")
        .bind(batch.join(","))
        .execute(&mut *db)
        .await?;
    let rows: Vec<(String, Option<bool>, Option<i32>)> = sqlx::query_as(
        "select n.id::text,d.email_enabled,d.version
 from private.offer_mail_fresh n left join private.offer_mail_delivery d on d.user_id=n.user_id",
    )
    .fetch_all(&mut *db)
    .await?;
    if rows.len() != batch.len() {
        return Err(ReadError::Invalid);
    }
    // Internal active lecturer roles are operational. The legacy version-one
    // default therefore applies even without an explicit enabled flag.
    let mail = rows
        .into_iter()
        .filter_map(|(id, enabled, version)| {
            super::mail_worker::email_enabled(enabled == Some(true), version, true).then_some(id)
        })
        .collect::<Vec<_>>();
    let mail = super::consent_effects::Source::Publication
        .select(db, "course_offer_published", &mail, &[])
        .await?
        .email;
    if !mail.is_empty() {
        sqlx::query("insert into private.offer_mail_outbox(notification_id,occurrence_at)
 select n.id,n.created_at from private.offer_mail_fresh n join private.offer_mail_delivery d on d.user_id=n.user_id
 where n.id=any($1::text[]::uuid[]) and (d.email_enabled or d.version=1)")
 .bind(mail).execute(&mut *db).await?;
    }
    super::consent_effects::finish(db).await
}
