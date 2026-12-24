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
            inserted = super::dao::reminders(db, kinds, resources, utc(now)).await?;
        }
    }
    if !inserted.is_empty() {
        enqueue(db, &inserted, now).await?
    }
    crate::invoice_repository::mutation_dao::refresh_notifications(db, utc(now)).await?;
    Ok(json!(inserted.len()))
}
async fn enqueue(db: &mut PgConnection, ids: &[String], now: Timestamp) -> Result<()> {
    let allowed = consent_effects::Source::Reminders
        .select(db, "task_due", ids, ids)
        .await?;
    if !allowed.email.is_empty() && super::dao::delivery(db).await? {
        let mail = Mail::load(db).await?;
        if mail.email && mail.verified {
            super::dao::email(db, &allowed.email).await?;
        }
    }
    if !allowed.push.is_empty()
        && crate::invoice_repository::projection_dao::notice_push()
            .scalar_optional::<bool>(&mut *db)
            .await?
            .unwrap_or_default()
    {
        super::dao::push(db, &allowed.push, utc(now)).await?;
    }
    consent_effects::finish(db).await
}
