use super::Result;
use crate::invoice_repository::builder::statement;
use sea_query::Query;
use sqlx::PgConnection;

pub(super) async fn taken(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("taken")
            .from(("private", "invite_address_taken"))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
