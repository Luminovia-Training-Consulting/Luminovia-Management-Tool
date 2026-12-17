//! Atomic import completion and its business activity.
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

fn fill_statement(job: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "import_jobs"))
        .value("status", Expr::Constant("filled".into()))
        .and_where(Expr::col("id").eq(uuid(job)))
        .and_where(Expr::col("status").eq(Expr::Constant("published".into())))
        .returning_col("id")
        .take();
    let events = business("jobs", "updated", Expr::col(("c", "id")));
    business_write(write, events, None)
}

/// Exact statement bytes shared with the reader and capacity installer.
pub fn filled_job_statement() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(fill_statement("")));
    &SQL
}

pub(super) async fn fill(db: &mut PgConnection, job: &str) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&fill_statement(job));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn filled_job_activity_hooks() -> &'static [ActivityHook] {
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [filled_job_statement()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("public.jobs", "id", "all", &*COMMANDS)]);
    &*HOOKS
}
