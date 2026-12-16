//! Bound statements for course-series planning. The caller retains its transaction.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::PgConnection;

fn exam_statement(run: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    let write = Query::insert()
        .into_table(("private", "calendar_exam"))
        .columns(["run_id", "required", "updated_by"])
        .values_panic([
            uuid(run).into(),
            Expr::Constant(true.into()).into(),
            Func::cust("auth.uid").into(),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    business_write(
        write,
        business("course_exam_settings", "created", uuid(run)),
        None,
    )
}

pub(super) async fn create_exam(db: &mut PgConnection, run: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&exam_statement(run));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub fn plan_exam_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    use crate::invoice_repository::activity_dao::wire;
    use std::sync::LazyLock;
    static SQL: LazyLock<String> = LazyLock::new(|| wire(exam_statement("")));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> =
        LazyLock::new(|| [("private.course_exam_settings", "run_id", "all", &*COMMANDS)]);
    &*HOOKS
}

fn template_query(template: &str, org: &str, manager: bool) -> SelectStatement {
    Query::select()
        .column("exam_required")
        .from(("private", "calendar_templates"))
        .and_where(Expr::col("id").eq(uuid(template)))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(
            Expr::col("owner_organisation_id")
                .eq(uuid(org))
                .or(Expr::val(manager).and(Expr::col("owner_organisation_id").is_null())),
        )
        .and_where(
            Expr::val(manager).or(Expr::col("building_block_id")
                .is_null()
                .and(Expr::col("building_block_source_id").is_null())),
        )
        .lock_shared()
        .to_owned()
}

/// Lock the visible template while the series is created.
pub(super) async fn exam_required(
    db: &mut PgConnection,
    template: &str,
    org: &str,
    manager: bool,
) -> Result<Option<bool>, sqlx::Error> {
    let (sql, args) = statement(&template_query(template, org, manager));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

/// Record the request after all runs have been created in the same transaction.
pub(super) async fn record_request(
    db: &mut PgConnection,
    request: Option<String>,
    digest: Vec<u8>,
    runs: String,
    org: String,
    zone: String,
    patterns: String,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "calendar_requests"))
            .columns([
                "actor_id",
                "request_id",
                "request_digest",
                "run_ids",
                "organisation_id",
                "time_zone",
                "patterns",
            ])
            .values_panic([
                Func::cust("auth.uid").into(),
                Expr::val(request).cast_as("text").cast_as("uuid").into(),
                Expr::val(digest).into(),
                Expr::val(runs).cast_as("text").cast_as("uuid[]").into(),
                Expr::val(org).cast_as("text").cast_as("uuid").into(),
                Expr::val(zone).into(),
                Expr::val(patterns).cast_as("text").cast_as("jsonb").into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_read_keeps_scope_and_shared_lock() {
        let (sql, _) = statement(&template_query("template-input", "org-input", true));
        let sql = sql.0.as_str();
        assert!(!sql.contains("template-input") && !sql.contains("org-input"));
        assert!(sql.contains("IS NULL"));
        assert!(sql.ends_with("FOR SHARE"));
        assert!(!sql.contains(" OF "));
    }
}
