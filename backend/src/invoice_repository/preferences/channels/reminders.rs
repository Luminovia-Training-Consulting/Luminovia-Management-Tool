//! Single transaction for rate limiting, due work and both outboxes. Limit
//! each source before deduplication to preserve the existing refresh window.
use super::super::*;
use super::Mail;
use crate::invoice_repository::consent_effects;
use crate::invoice_repository::period::stamp;
use crate::invoice_repository::reminder_sources::Window;

pub(in super::super) async fn refresh(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let Some((enabled, last)) =
        crate::invoice_repository::projection_dao::personal_write_notifications()
            .record_optional::<(bool, Option<String>)>(&mut *db)
            .await?
    else {
        return Ok(json!(0));
    };
    let now = Timestamp::now();
    if last
        .as_deref()
        .map(stamp)
        .transpose()?
        .is_some_and(|t| now.as_microsecond() - t.as_microsecond() < 60_000_000)
    {
        return Ok(json!(0));
    }
    let mut inserted = vec![];
    if enabled {
        let (kinds, resources): (Vec<String>, Vec<String>) =
            Window::new(now)?.due(db).await?.into_iter().unzip();
        if !resources.is_empty() {
            inserted=sqlx::query_scalar::<_,String>("insert into private.channel_write_reminders(user_id,kind,resource_id,created_at)
 select auth.uid(),p.kind,p.resource::uuid,$3::text::timestamptz from unnest($1::text[],$2::text[]) as p(kind,resource)
 on conflict do nothing returning id::text").bind(kinds).bind(resources).bind(utc(now)).fetch_all(&mut *db).await?;
        }
    }
    if !inserted.is_empty() {
        enqueue(db, &inserted, now).await?
    }
    sqlx::query(
        "update private.personal_write_notifications set last_refresh_at=$1::text::timestamptz",
    )
    .bind(utc(now))
    .execute(db)
    .await?;
    Ok(json!(inserted.len()))
}
async fn enqueue(db: &mut PgConnection, ids: &[String], now: Timestamp) -> Result<()> {
    let allowed = consent_effects::Source::Reminders
        .select(db, "task_due", ids, ids)
        .await?;
    if !allowed.email.is_empty()
        && sqlx::query_scalar::<_, bool>(
            "select exists(select from private.notice_delivery_options)",
        )
        .fetch_one(&mut *db)
        .await?
    {
        let mail = Mail::load(db).await?;
        if mail.email && mail.verified {
            sqlx::query(
                "insert into private.channel_write_email(notification_id,occurrence_at)
 select n.id,n.created_at from private.channel_write_reminders n where n.id=any($1::text[]::uuid[])
 on conflict do nothing",
            )
            .bind(&allowed.email)
            .execute(&mut *db)
            .await?;
        }
    }
    if !allowed.push.is_empty()
        && crate::invoice_repository::projection_dao::notice_push()
            .scalar_optional::<bool>(&mut *db)
            .await?
            .unwrap_or_default()
    {
        sqlx::query("insert into private.channel_write_push(notification_id,occurrence_at,subscription_id,subscription_generation)
 select n.id,n.created_at,d.id,d.consent_generation from private.channel_write_reminders n cross join private.notice_devices d
 where n.id=any($1::text[]::uuid[]) and d.expires_at>$2::text::timestamptz on conflict do nothing")
 .bind(&allowed.push).bind(utc(now)).execute(&mut *db).await?;
    }
    consent_effects::finish(db).await
}
