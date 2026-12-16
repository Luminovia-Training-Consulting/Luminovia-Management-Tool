//! Typed database boundary for creating internal notification records.
use sqlx::PgConnection;

/// Establish the trigger context for one native notification insert.
/// Returns false when this transaction is using the legacy trigger path.
pub(super) async fn enable_native_notice(
    db: &mut PgConnection,
    origin: &str,
    kind: &str,
    resource: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, String>(
        "select set_config('luminovia.notice_origin',$1,true),
                set_config('luminovia.notice_kind',$2,true),
                set_config('luminovia.notice_resource',$3::text::uuid::text,true),
                set_config('luminovia.notice_ids','',true),
                set_config('luminovia.notice_insert','rust-v1',true)
         from private.reader_installation
         where edition='internal' and current_user='authenticated'",
    )
    .bind(origin)
    .bind(kind)
    .bind(resource)
    .fetch_optional(&mut *db)
    .await
    .map(|row| row.is_some())
}
