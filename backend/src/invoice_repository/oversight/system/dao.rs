//! Database queries for the redacted platform system, storage, and release overview.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn installation_query() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col("edition").cast_as("text"), "edition")
        .expr_as(
            Expr::col("installed_release").cast_as("text"),
            "installed_release",
        )
        .expr_as(
            Expr::col("licensed_release").cast_as("text"),
            "licensed_release",
        )
        .column("lms_enabled")
        .expr_as(Expr::col("server_time").cast_as("text"), "server_time")
        .from(("private", "oversight_installation"))
        .take()
}

fn storage_query() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col("kind").cast_as("text"), "kind")
        .expr_as(Expr::col("status").cast_as("text"), "status")
        .column("archived")
        .expr_as(
            Expr::col("document_count").cast_as("bigint"),
            "document_count",
        )
        .expr_as(Expr::col("total_bytes").cast_as("bigint"), "total_bytes")
        .from(("private", "oversight_storage"))
        .take()
}

fn storage_versions_query() -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::col("version_count").cast_as("bigint"),
            "version_count",
        )
        .expr_as(Expr::col("total_bytes").cast_as("bigint"), "total_bytes")
        .from(("private", "oversight_storage_versions"))
        .take()
}

fn entities_query() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col("profiles").cast_as("bigint"), "profiles")
        .expr_as(Expr::col("lecturers").cast_as("bigint"), "lecturers")
        .expr_as(
            Expr::col("organisations").cast_as("bigint"),
            "organisations",
        )
        .expr_as(
            Expr::col("course_templates").cast_as("bigint"),
            "course_templates",
        )
        .expr_as(Expr::col("course_runs").cast_as("bigint"), "course_runs")
        .expr_as(
            Expr::col("jobs_published").cast_as("bigint"),
            "jobs_published",
        )
        .expr_as(Expr::col("jobs_filled").cast_as("bigint"), "jobs_filled")
        .expr_as(
            Expr::col("support_tickets_open").cast_as("bigint"),
            "support_tickets_open",
        )
        .expr_as(
            Expr::col("mail_outbox_pending").cast_as("bigint"),
            "mail_outbox_pending",
        )
        .expr_as(
            Expr::col("mail_outbox_failed").cast_as("bigint"),
            "mail_outbox_failed",
        )
        .expr_as(
            Expr::col("audit_events_total").cast_as("bigint"),
            "audit_events_total",
        )
        .expr_as(
            Expr::col("latest_audit_at").cast_as("text"),
            "latest_audit_at",
        )
        .from(("private", "oversight_entities"))
        .take()
}

pub(super) async fn installation(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&installation_query());
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn storage(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&storage_query());
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn storage_versions(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&storage_versions_query());
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn entities(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&entities_query());
    sqlx::query_with(sql, args).fetch_optional(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_queries_read_only_scoped_oversight_views() {
        let queries = [
            (
                "oversight_installation",
                statement(&installation_query()).0.0,
            ),
            ("oversight_storage", statement(&storage_query()).0.0),
            (
                "oversight_storage_versions",
                statement(&storage_versions_query()).0.0,
            ),
            ("oversight_entities", statement(&entities_query()).0.0),
        ];
        for (view, sql) in queries {
            assert!(
                sql.contains(&format!(r#""private"."{view}""#)),
                "missing view {view} in {sql}"
            );
            for forbidden in ["secret", "password", "token", "vault"] {
                assert!(
                    !sql.to_ascii_lowercase().contains(forbidden),
                    "unexpected {forbidden} in {sql}"
                );
            }
        }
    }
}
