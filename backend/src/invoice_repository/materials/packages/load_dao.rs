use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};

use sqlx::{PgConnection, postgres::PgRow};

pub(super) fn packages<'a>(
    db: &'a mut PgConnection,
    h5p: bool,
    key: Option<&str>,
    limit: u64,
) -> std::pin::Pin<Box<dyn futures_core::Stream<Item = Result<PgRow, sqlx::Error>> + Send + 'a>> {
    let source = if h5p {
        "materials_h5p"
    } else {
        "materials_scorm"
    };
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("p", "version_id")).cast_as("text"), "id")
        .columns([("p", "title"), ("p", "expected_sha256")])
        .expr_as(
            Expr::col(("p", "published_at")).cast_as("text"),
            "published_at",
        )
        .expr_as(
            Expr::col(("p", "withdrawn_at")).cast_as("text"),
            "withdrawn_at",
        )
        .columns(
            [
                "scanner_version",
                "sha256",
                "status",
                "kind",
                "document_status",
                "mime_type",
            ]
            .map(|field| ("v", field)),
        )
        .from_as(("private", source), "p")
        .join_as(
            JoinType::LeftJoin,
            ("private", "materials_clean"),
            "v",
            Expr::col(("v", "id")).equals(("p", "version_id")),
        )
        .order_by(("p", "published_at"), Order::Desc)
        .order_by(("p", "version_id"), Order::Asc)
        .limit(limit);
    if h5p {
        query
            .column(("p", "practice"))
            .expr_as(Expr::col(("p", "progress")).cast_as("text"), "progress")
            .expr_as(
                Expr::col(("p", "completed_at")).cast_as("text"),
                "completed_at",
            )
            .expr_as(Expr::col(("p", "best_score")).cast_as("text"), "score");
    } else {
        query
            .column(("p", "playback"))
            .expr_as(Expr::col(("p", "lessons")).cast_as("text"), "lessons");
    }
    if let Some(key) = key {
        query.and_where(Expr::col(("p", "version_id")).eq(uuid(key)));
    }
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch(db)
}
