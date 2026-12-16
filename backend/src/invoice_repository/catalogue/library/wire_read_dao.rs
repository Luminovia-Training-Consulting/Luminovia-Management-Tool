use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

use super::super::Result;

fn optional_text(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned)).cast_as("text")
}

pub(super) async fn codes(
    db: &mut PgConnection,
    after: Option<&str>,
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("code")
            .from(("private", "library_blocks"))
            .and_where(
                optional_text(after)
                    .is_null()
                    .or(Expr::col("id").gt(optional_text(after).cast_as("uuid"))),
            )
            .order_by(("library_blocks", "id"), Order::Asc)
            .limit(250),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn block(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["code", "duration_days"])
            .expr_as(
                Expr::col("duration_hours").cast_as("float8"),
                "duration_hours",
            )
            .column("notes")
            .from(("private", "library_blocks"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn sources(db: &mut PgConnection, key: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["file_name", "sha256", "page_count", "content_pages"])
            .expr(text("created_on"))
            .expr(text("revision_on"))
            .column("is_primary")
            .from(("private", "library_sources"))
            .and_where(Expr::col("building_block_id").eq(uuid(key)))
            .order_by("is_primary", Order::Desc)
            .order_by(("library_sources", "revision_on"), Order::Desc)
            .order_by(("library_sources", "id"), Order::Asc)
            .limit(501),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn templates(
    db: &mut PgConnection,
    after: Option<&str>,
    company: Option<&str>,
) -> Result<Vec<PgRow>> {
    let (sql, args) =
        statement(
            Query::select()
                .expr(text("id"))
                .columns([
                    "title",
                    "description",
                    "syllabus",
                    "prerequisites",
                    "exam_required",
                ])
                .expr(text("archived_at"))
                .expr(text("owner_organisation_id"))
                .expr(text("building_block_id"))
                .expr(text("building_block_source_id"))
                .from(("private", "library_templates"))
                .and_where(
                    optional_text(after)
                        .is_null()
                        .or(Expr::col("id").gt(optional_text(after).cast_as("uuid"))),
                )
                .and_where(optional_text(company).is_null().or(
                    Expr::col("owner_organisation_id").eq(optional_text(company).cast_as("uuid")),
                ))
                .order_by(("library_templates", "id"), Order::Asc)
                .limit(50),
        );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn linked(
    db: &mut PgConnection,
    template: &str,
    before_at: Option<&str>,
    before_id: Option<&str>,
) -> Result<Vec<PgRow>> {
    let timestamp = || optional_text(before_at).cast_as("timestamptz");
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("created_at"))
            .column("time_zone")
            .from(("private", "library_linked_runs"))
            .and_where(Expr::col("template_id").eq(uuid(template)))
            .and_where(
                optional_text(before_at)
                    .is_null()
                    .or(Expr::col("created_at").lt(timestamp()))
                    .or(Expr::col("created_at")
                        .eq(timestamp())
                        .and(Expr::col("id").gt(optional_text(before_id).cast_as("uuid")))),
            )
            .order_by(("library_linked_runs", "created_at"), Order::Desc)
            .order_by(("library_linked_runs", "id"), Order::Asc)
            .limit(250),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn export_run(
    db: &mut PgConnection,
    run: &str,
    company: &str,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("template_id"))
            .column("time_zone")
            .expr(text("delivery_type"))
            .expr(text("teaching_language"))
            .columns(["venue", "required"])
            .from(("private", "library_export_runs"))
            .and_where(Expr::col("id").eq(uuid(run)))
            .and_where(Expr::col("organisation_id").eq(uuid(company))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn export_slots(
    db: &mut PgConnection,
    run: &str,
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "library_export_sessions"))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .order_by(("library_export_sessions", "starts_at"), Order::Asc)
            .order_by(("library_export_sessions", "ends_at"), Order::Asc)
            .limit(61),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn export_course(
    db: &mut PgConnection,
    template: &str,
    company: &str,
    from_run: bool,
) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column(("framework_companies", "name"))
            .column(("library_templates", "title"))
            .column(("library_templates", "description"))
            .column(("library_templates", "syllabus"))
            .column(("library_templates", "prerequisites"))
            .column(("library_templates", "exam_required"))
            .from(("private", "library_templates"))
            .join(
                JoinType::InnerJoin,
                ("private", "framework_companies"),
                Expr::col(("framework_companies", "listed"))
                    .and(Expr::col(("framework_companies", "id")).eq(uuid(company))),
            )
            .and_where(Expr::col(("library_templates", "id")).eq(uuid(template)))
            .and_where(
                Expr::col(("library_templates", "owner_organisation_id"))
                    .eq(Expr::col(("framework_companies", "id")))
                    .or(Expr::val(from_run)
                        .and(Expr::col(("library_templates", "owner_organisation_id")).is_null())),
            ),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
