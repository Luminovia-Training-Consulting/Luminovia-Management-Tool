//! Read the authorised, context-scoped upload status row.
use crate::invoice_repository::builder::{statement, text};
use sea_query::{ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn status(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("owner_id"), "owner_id")
            .expr_as(text("uploaded_by"), "uploaded_by")
            .expr_as(text("scope"), "scope")
            .expr_as(text("kind"), "kind")
            .expr_as(text("room_id"), "room_id")
            .expr_as(text("job_id"), "job_id")
            .column("original_name")
            .column("mime_type")
            .expr_as(
                sea_query::Expr::col("size_bytes").cast_as("bigint"),
                "size_bytes",
            )
            .expr_as(text("status"), "status")
            .expr_as(
                sea_query::Expr::col("created_at").cast_as("text"),
                "created_at",
            )
            .column("sha256")
            .column("internal")
            .column("purpose")
            .expr_as(text("version_status"), "version_status")
            .column("expected_sha256")
            .column("version_mime")
            .from(("private", "academy_upload_status")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
