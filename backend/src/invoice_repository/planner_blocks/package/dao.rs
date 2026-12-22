//! Package storage keeps paired schedule keys and content bound as arrays.
use super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    MAX_PAYMENTS,
    builder::{statement, text, uuid},
    period,
};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Order, Query};

pub(super) async fn native(
    db: &mut PgConnection,
    org: &str,
    visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .exprs(["run_id", "job_id"].map(text))
            .columns(["title", "job_title"])
            .exprs(["starts_at", "ends_at"].map(text))
            .from_as(("private", "block_native"), "n")
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .order_by(("n", "run_id"), Order::Asc)
            .order_by(("n", "job_id"), Order::Asc)
            .order_by(("n", "starts_at"), Order::Asc)
            .order_by(("n", "ends_at"), Order::Asc)
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    period::visit_limited(db, sqlx::query_with(sql, args), visit).await
}

pub(super) async fn schedule(
    db: &mut PgConnection,
    org: &str,
    source: &str,
    version: &str,
    plans: Vec<(String, String)>,
) -> Result<()> {
    let (keys, contents): (Vec<_>, Vec<_>) = plans.into_iter().unzip();
    let unpack = |values: Vec<String>| {
        Expr::from(Func::cust("pg_catalog.unnest").arg(Expr::val(values).cast_as("text[]")))
    };
    let rows = Query::select()
        .expr(uuid(org))
        .expr(Expr::val(source))
        .expr(unpack(keys))
        .expr(Expr::val(version))
        .expr(unpack(contents).cast_as("jsonb"))
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "block_load_schedule"))
            .columns([
                "organisation_id",
                "source_key",
                "external_id",
                "source_version",
                "source",
            ])
            .select_from_checked(rows)
            .on_conflict(
                OnConflict::columns(["organisation_id", "source_key", "external_id"])
                    .do_nothing()
                    .to_owned(),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) struct Import<'a> {
    pub job: &'a str,
    pub run: &'a str,
    pub org: &'a str,
    pub source_key: &'a str,
    pub source_version: &'a str,
    pub external: &'a str,
    pub module: &'a str,
    pub source: String,
    pub provisional: bool,
}
pub(super) async fn record(db: &mut PgConnection, entry: Import<'_>) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "block_load_imports"))
            .columns([
                "job_id",
                "course_run_id",
                "organisation_id",
                "source_key",
                "source_version",
                "external_id",
                "module_key",
                "source",
                "provisional",
            ])
            .values_panic([
                uuid(entry.job),
                uuid(entry.run),
                uuid(entry.org),
                Expr::val(entry.source_key),
                Expr::val(entry.source_version),
                Expr::val(entry.external),
                Expr::val(entry.module),
                Expr::val(entry.source).cast_as("text").cast_as("jsonb"),
                Expr::val(entry.provisional),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
