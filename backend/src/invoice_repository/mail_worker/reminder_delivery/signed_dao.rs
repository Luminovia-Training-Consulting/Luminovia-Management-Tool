//! Consent hooks verify the precise registered text of each relay write.
use super::{PgConnection, Result};
pub(super) async fn enqueue(
    db: &mut PgConnection,
    emails: &[String],
    devices: &[String],
) -> Result<()> {
    for (sql, ids) in [
        (crate::reminder_sql::EMAIL, emails),
        (crate::reminder_sql::PUSH, devices),
    ] {
        if !ids.is_empty() {
            sqlx::query(sql).bind(ids).execute(&mut *db).await?;
        }
    }
    Ok(())
}
