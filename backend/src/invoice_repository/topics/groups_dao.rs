use sqlx::PgConnection;

use super::super::Result;

/// Candidate roster used to validate both restricted-topic invitees and
/// participant-course members. A single bound flag keeps the policy query
/// shared while preserving the staff-only path for restricted groups.
pub(super) async fn candidates(
    db: &mut PgConnection,
    include_participants: bool,
) -> Result<Vec<String>> {
    sqlx::query_scalar::<_, String>(
        "select id::text from private.topics_candidates \
         where staff or ($1 and participant) order by id limit 102",
    )
    .bind(include_participants)
    .fetch_all(db)
    .await
    .map_err(Into::into)
}
