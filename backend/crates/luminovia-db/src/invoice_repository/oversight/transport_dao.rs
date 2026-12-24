use crate::invoice_repository::builder::statement;
use sea_query::{Expr, Query};
use sqlx::PgConnection;

pub(super) async fn available(db: &mut PgConnection) -> Result<Option<()>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "oversight_transport"))
            .limit(1),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await
        .map(|row| row.map(|_| ()))
}
