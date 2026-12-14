//! Both outboxes use the exact same occurrence timestamps. Keep all
//! per-channel preference checks and device-generation checks in place.
use super::{Assignment, PgConnection, Result};
use crate::invoice_repository::{MAX_PAYMENTS, ReadError, consent_effects::Approved};
use std::collections::BTreeSet;

/// A person may simultaneously own the assignment, be a reviewer and
/// perform the correction. The command revalidates each recipient on write.
pub(super) async fn correction(db: &mut PgConnection) -> Result<Vec<String>> {
    let mut stream = sqlx::query_scalar::<_, String>(
        "select id::text from private.correct_managers
         union all select lecturer_id::text from private.correct_claims
         union all select auth.uid()::text",
    )
    .fetch(db);
    let mut unique = BTreeSet::new();
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        unique.insert(row?);
        if unique.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
    }
    Ok(unique.into_iter().collect())
}
pub(super) async fn queue(
    db: &mut PgConnection,
    recipients: Approved,
    assignment: Option<Assignment>,
) -> Result<()> {
    if recipients.email.is_empty() && recipients.push.is_empty() {
        return Ok(());
    }
    let state = assignment.map(Assignment::label);
    sqlx::query(
        "with batch as materialized (
            select n.id,n.created_at,n.user_id from private.native_notice_rows n
            where n.id=any($1::text[]::uuid[]) or n.id=any($2::text[]::uuid[])
        ), mail as (
            insert into private.native_notice_email(notification_id,occurrence_at,assignment_change_state)
            select n.id,n.created_at,$3 from batch n where n.id=any($1::text[]::uuid[])
            on conflict do nothing
        )
            insert into private.native_notice_push(notification_id,occurrence_at,subscription_id,subscription_generation)
            select n.id,n.created_at,s.id,s.consent_generation
            from batch n join private.native_notice_devices s on s.user_id=n.user_id
            where n.id=any($2::text[]::uuid[]) on conflict do nothing")
      .bind(&recipients.email).bind(&recipients.push).bind(state).execute(db).await?;
    Ok(())
}
