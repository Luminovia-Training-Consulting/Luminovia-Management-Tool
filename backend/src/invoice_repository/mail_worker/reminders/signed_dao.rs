//! The relay installer verifies the fingerprint of reminder inserts.
use super::{PendingReminders, PgConnection, Result};
pub(super) async fn insert(
    db: &mut PgConnection,
    pending: &PendingReminders,
) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(crate::reminder_sql::INSERT)
        .bind(&pending.users)
        .bind(&pending.kinds)
        .bind(&pending.resources)
        .fetch_all(db)
        .await?)
}
