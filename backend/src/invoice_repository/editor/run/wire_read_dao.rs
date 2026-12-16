//! Read the template facts used by the run editor.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn template(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("owner_organisation_id"), "owner_organisation_id")
            .column("exam_required")
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .expr_as(
                Expr::col("building_block_id")
                    .is_not_null()
                    .or(Expr::col("building_block_source_id").is_not_null()),
                "from_catalogue",
            )
            .from(("private", "editor_templates"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
