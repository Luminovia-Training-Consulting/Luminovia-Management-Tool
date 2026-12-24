//! Storage operations for the authenticated PWA publisher.
use crate::invoice_repository::{ReadError, builder::statement};
use sea_query::{LockType, Query};
use sqlx::PgConnection;

pub(super) async fn guards(db: &mut PgConnection) -> Result<(), ReadError> {
    for (table, column, ordered) in [
        ("pwa_publish_installation", "installation_id", false),
        ("pwa_publish_actor", "id", false),
        ("pwa_publish_roles", "role", true),
    ] {
        let mut select = Query::select();
        select
            .column(column)
            .from(("private", table))
            .lock(LockType::Share);
        if ordered {
            select.order_by(column, sea_query::Order::Asc);
        }
        let (sql, args) = statement(&select);
        if sqlx::query_with(sql, args)
            .fetch_all(&mut *db)
            .await?
            .is_empty()
        {
            return Err(ReadError::Denied);
        }
    }
    Ok(())
}
