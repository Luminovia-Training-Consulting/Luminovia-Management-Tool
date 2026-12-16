//! The deployment guard authenticates the exact outgoing activity statements.
use super::{INVALID, PgConnection, Result};
pub(super) async fn suppress(
    db: &mut PgConnection,
    at: String,
    event: Option<String>,
) -> Result<()> {
    let suppress = if event.is_some() {
        crate::invoice_repository::delivery_activity::SUPPRESSED
    } else {
        crate::worker_transitions::SUPPRESSED
    };
    let mut write = sqlx::query(suppress).bind(at);
    if let Some(event) = event {
        write = write.bind(event);
    }
    if write.execute(db).await?.rows_affected() != 1 {
        return Err(INVALID);
    }
    Ok(())
}
