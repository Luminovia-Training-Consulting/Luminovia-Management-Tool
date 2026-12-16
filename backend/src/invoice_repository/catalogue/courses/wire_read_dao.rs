//! Read projections for the scoped catalogue course views.
use super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};

pub(super) async fn template(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "title",
                "description",
                "syllabus",
                "prerequisites",
                "exam_required",
            ])
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .expr_as(text("owner_organisation_id"), "owner_organisation_id")
            .expr_as(text("amount"), "amount")
            .columns(["currency", "rate_unit"])
            .expr_as(
                Expr::col("building_block_id")
                    .is_not_null()
                    .or(Expr::col("building_block_source_id").is_not_null()),
                "sourced",
            )
            .column("live")
            .from(("private", "catalogue_template")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn topics(db: &mut PgConnection) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("topic_id"), "topic_id")
            .from(("private", "catalogue_subjects"))
            .order_by("topic_id", Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

fn offers_query() -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("status"), "status")
        .column("lifecycle_version")
        .from(("private", "catalogue_offers"))
        .order_by("id", Order::Asc)
        .limit(50001)
        .to_owned()
}

pub(super) async fn offers(db: &mut PgConnection) -> Result<Vec<(String, String, i32)>> {
    let (sql, args) = statement(&offers_query());
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn run(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("template_id"), "template_id")
            .expr_as(text("organisation_id"), "organisation_id")
            .columns([
                "time_zone",
                "delivery_type",
                "venue",
                "teaching_language",
                "published",
            ])
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .columns(["required", "version", "exam_editor", "available"])
            .from(("private", "catalogue_runs")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn times(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "catalogue_times"))
            .order_by(("catalogue_times", "starts_at"), Order::Asc)
            .order_by(("catalogue_times", "id"), Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn version(db: &mut PgConnection) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "catalogue_runs")),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn editor_expiry(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<Option<String>>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("expires_at"), "expires_at")
            .from(("private", "exam_editors"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_order_by_projected_text_id() {
        let (sql, _) = statement(&offers_query());
        assert!(sql.0.contains(r#"CAST("id" AS text) AS "id""#));
        assert!(sql.0.contains(r#"ORDER BY "id" ASC"#));
        assert!(sql.0.ends_with("LIMIT $1"));
    }
}
