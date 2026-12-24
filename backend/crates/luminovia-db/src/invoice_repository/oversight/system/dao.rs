//! Database queries for the redacted platform system, storage, and release overview.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::PgConnection;

#[derive(sqlx::FromRow)]
pub(super) struct InstallationRow {
    pub(super) edition: String,
    pub(super) installed_release: Option<String>,
    pub(super) licensed_release: Option<String>,
    pub(super) lms_enabled: bool,
    pub(super) server_time: String,
}

#[derive(sqlx::FromRow)]
pub(super) struct StorageRow {
    pub(super) kind: String,
    pub(super) status: String,
    pub(super) archived: bool,
    pub(super) document_count: i64,
    pub(super) total_bytes: i64,
}

#[derive(sqlx::FromRow)]
pub(super) struct StorageVersionsRow {
    pub(super) version_count: i64,
    pub(super) total_bytes: i64,
}

#[derive(sqlx::FromRow)]
pub(super) struct EntitiesRow {
    pub(super) profiles: i64,
    pub(super) lecturers: i64,
    pub(super) organisations: i64,
    pub(super) course_templates: i64,
    pub(super) course_runs: i64,
    pub(super) jobs_published: i64,
    pub(super) jobs_filled: i64,
    pub(super) support_tickets_open: i64,
    pub(super) mail_outbox_pending: i64,
    pub(super) mail_outbox_failed: i64,
    pub(super) audit_events_total: i64,
    pub(super) latest_audit_at: Option<String>,
}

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
        .limit(1)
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
        .limit(257)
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
        .limit(1)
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
        .limit(1)
        .take()
}

pub(super) async fn installation(
    db: &mut PgConnection,
) -> Result<Option<InstallationRow>, sqlx::Error> {
    let (sql, args) = statement(&installation_query());
    sqlx::query_as_with::<_, InstallationRow, _>(sql, args)
        .fetch_optional(db)
        .await
}

pub(super) async fn storage(db: &mut PgConnection) -> Result<Vec<StorageRow>, sqlx::Error> {
    let (sql, args) = statement(&storage_query());
    sqlx::query_as_with::<_, StorageRow, _>(sql, args)
        .fetch_all(db)
        .await
}

pub(super) async fn storage_versions(
    db: &mut PgConnection,
) -> Result<Option<StorageVersionsRow>, sqlx::Error> {
    let (sql, args) = statement(&storage_versions_query());
    sqlx::query_as_with::<_, StorageVersionsRow, _>(sql, args)
        .fetch_optional(db)
        .await
}

pub(super) async fn entities(db: &mut PgConnection) -> Result<Option<EntitiesRow>, sqlx::Error> {
    let (sql, args) = statement(&entities_query());
    sqlx::query_as_with::<_, EntitiesRow, _>(sql, args)
        .fetch_optional(db)
        .await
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
            assert!(sql.contains("LIMIT"), "missing LIMIT in {sql}");
            for forbidden in ["secret", "password", "token", "vault"] {
                assert!(
                    !sql.to_ascii_lowercase().contains(forbidden),
                    "unexpected {forbidden} in {sql}"
                );
            }
        }
    }
}
