//! Lock only the selected personal documents, in stable order.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, JoinType, LockType, Order, Query, extension::postgres::PgFunc};
use sqlx::postgres::PgRow;
pub(super) async fn selected(db: &mut PgConnection, ids: Vec<String>) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("d", "id")).cast_as("text"))
            .expr(Expr::col(("d", "current_version_id")).cast_as("text"))
            .expr_as(
                Expr::col(("d", "client_id")).cast_as("text"),
                "document_key",
            )
            .expr_as(
                Expr::col(("d", "uploaded_by")).eq(crate::invoice_repository::builder::auth_uid()),
                "own",
            )
            .expr(Expr::col(("v", "client_id")).cast_as("text"))
            .columns([
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "sha256"),
                ("v", "size_bytes"),
            ])
            .expr_as(Expr::col(("s", "id")).is_not_null(), "staged")
            .from_as(("private", "import_uploads"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "import_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("d", "current_version_id"))
                    .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "import_staged"),
                "s",
                Expr::col(("s", "id")).equals(("v", "id")),
            )
            .and_where(Expr::col(("d", "scope")).eq(Expr::Constant("personal".into())))
            .and_where(Expr::col(("d", "current_version_id")).eq(PgFunc::any(
                Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
            )))
            .order_by(("d", "id"), Order::Asc)
            .lock_with_tables(LockType::Update, ["d"]),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
