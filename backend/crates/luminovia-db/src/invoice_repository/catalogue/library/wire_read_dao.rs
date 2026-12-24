use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

use super::super::Result;

fn codes_query(after: Option<&str>) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr(text("id"))
        .column("code")
        .from(("private", "library_blocks"));
    if let Some(after) = after {
        query.and_where(Expr::col("id").gt(uuid(after)));
    }
    query
        .order_by(("library_blocks", "id"), Order::Asc)
        .limit(250)
        .take()
}

pub(super) async fn codes(
    db: &mut PgConnection,
    after: Option<&str>,
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(&codes_query(after));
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

fn templates_query(after: Option<&str>, company: Option<&str>) -> SelectStatement {
    let mut query = Query::select();
    query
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
        .from(("private", "library_templates"));
    if let Some(after) = after {
        query.and_where(Expr::col("id").gt(uuid(after)));
    }
    if let Some(company) = company {
        query.and_where(Expr::col("owner_organisation_id").eq(uuid(company)));
    }
    query
        .order_by(("library_templates", "id"), Order::Asc)
        .limit(50)
        .take()
}

pub(super) async fn templates(
    db: &mut PgConnection,
    after: Option<&str>,
    company: Option<&str>,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&templates_query(after, company));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

fn linked_query(
    template: &str,
    before_at: Option<&str>,
    before_id: Option<&str>,
) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr(text("id"))
        .expr(text("created_at"))
        .column("time_zone")
        .from(("private", "library_linked_runs"))
        .and_where(Expr::col("template_id").eq(uuid(template)));
    if let (Some(at), Some(bid)) = (before_at, before_id) {
        let timestamp = Expr::val(at.to_owned())
            .cast_as("text")
            .cast_as("timestamptz");
        query.and_where(
            Expr::col("created_at")
                .lt(timestamp.clone())
                .or(Expr::col("created_at")
                    .eq(timestamp)
                    .and(Expr::col("id").gt(uuid(bid)))),
        );
    }
    query
        .order_by(("library_linked_runs", "created_at"), Order::Desc)
        .order_by(("library_linked_runs", "id"), Order::Asc)
        .limit(250)
        .take()
}

pub(super) async fn linked(
    db: &mut PgConnection,
    template: &str,
    before_at: Option<&str>,
    before_id: Option<&str>,
) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(&linked_query(template, before_at, before_id));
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

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn library_queries_omit_optional_predicates_when_absent() {
        let codes_plain = codes_query(None).to_string(PostgresQueryBuilder);
        assert!(!codes_plain.contains("IS NULL"), "{codes_plain}");
        assert!(!codes_plain.contains("\"id\" >"), "{codes_plain}");

        let codes_after = codes_query(Some("00000000-0000-4000-8000-000000000001"))
            .to_string(PostgresQueryBuilder);
        assert!(!codes_after.contains("IS NULL"), "{codes_after}");
        assert!(codes_after.contains("\"id\" >"), "{codes_after}");

        let tpl_plain = templates_query(None, None).to_string(PostgresQueryBuilder);
        assert!(!tpl_plain.contains("IS NULL"), "{tpl_plain}");
        assert!(!tpl_plain.contains("\"id\" >"), "{tpl_plain}");
        assert!(
            !tpl_plain.contains("owner_organisation_id\" ="),
            "{tpl_plain}"
        );

        let tpl_filtered = templates_query(
            Some("00000000-0000-4000-8000-000000000001"),
            Some("00000000-0000-4000-8000-000000000002"),
        )
        .to_string(PostgresQueryBuilder);
        assert!(!tpl_filtered.contains("IS NULL"), "{tpl_filtered}");
        assert!(tpl_filtered.contains("\"id\" >"), "{tpl_filtered}");
        assert!(
            tpl_filtered.contains("owner_organisation_id\" ="),
            "{tpl_filtered}"
        );

        let linked_plain = linked_query("00000000-0000-4000-8000-000000000001", None, None)
            .to_string(PostgresQueryBuilder);
        assert!(!linked_plain.contains("IS NULL"), "{linked_plain}");
        assert!(!linked_plain.contains("created_at\" <"), "{linked_plain}");

        let linked_cursor = linked_query(
            "00000000-0000-4000-8000-000000000001",
            Some("2026-12-01T10:00:00Z"),
            Some("00000000-0000-4000-8000-000000000002"),
        )
        .to_string(PostgresQueryBuilder);
        assert!(!linked_cursor.contains("IS NULL"), "{linked_cursor}");
        assert!(linked_cursor.contains("created_at\" <"), "{linked_cursor}");
        assert!(linked_cursor.contains("\"id\" >"), "{linked_cursor}");
    }
}
