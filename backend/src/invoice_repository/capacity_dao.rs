//! Statement identities for the single-position fence and the terms guard.
//! Callers decide the allowed number of positions before sending the write.
use super::{
    ReadError,
    builder::{statement, uuid},
};
use sea_query::{Expr, ExprTrait, Func, IntoIden, Query, TableRef, UpdateStatement};
use sqlx::{PgConnection, postgres::PgQueryResult};
use std::sync::LazyLock;
#[derive(Clone, Copy)]
pub enum CapacityWrite {
    Price,
    Commission,
    Defaults,
    Assignment,
    Dependents,
}
impl CapacityWrite {
    pub fn signature(self) -> &'static str {
        static SQL: LazyLock<[String; 5]> = LazyLock::new(|| {
            [
                price(false, "", 0, 1),
                price(true, "", 0, 1),
                batch(None, &[], vec![]),
                assignment("", "", "", 1),
                batch(Some(""), &[], vec![]),
            ]
            .map(|q| statement(&q).0.0)
        });
        &SQL[self as usize]
    }
}
fn price(commission: bool, job: &str, version: i32, next: i32) -> UpdateStatement {
    let mut q = Query::update();
    q.table((
        "private",
        if commission {
            "commission_job"
        } else {
            "price_job"
        },
    ));
    if commission {
        q.value("amount", Expr::Constant(0.into()))
            .value("total_amount", Expr::Constant(0.into()));
    }
    q.value("terms_version", next)
        .value("capacity", 1i32)
        .and_where(Expr::col("id").eq(uuid(job)))
        .and_where(Expr::col("terms_version").eq(version))
        .take()
}
fn assignment(status: &str, job: &str, prior: &str, capacity: i32) -> UpdateStatement {
    Query::update()
        .table(("private", "removal_assignment_capacity"))
        .value("status", status.to_owned())
        .value("capacity", capacity)
        .and_where(Expr::col("id").eq(uuid(job)))
        .and_where(Expr::col("status").eq(prior.to_owned()))
        .take()
}
fn batch(status: Option<&str>, jobs: &[String], values: Vec<i32>) -> UpdateStatement {
    let table = if status.is_some() {
        "removal_dependent_capacity"
    } else {
        "price_unclaimed_jobs"
    };
    let source = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(jobs.to_vec()).cast_as("text[]")),
            "job",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(values).cast_as("integer[]")),
            "value",
        )
        .take();
    let mut q = Query::update();
    q.table(("private", table));
    if let Some(status) = status {
        q.value("status", status.to_owned())
            .value("capacity", Expr::col(("x", "value")));
    } else {
        q.value("terms_version", Expr::col(("x", "value")))
            .value("capacity", 1i32);
    }
    q.from(TableRef::SubQuery(Box::new(source), "x".into_iden()))
        .and_where(Expr::col((table, "id")).eq(Expr::col(("x", "job")).cast_as("uuid")))
        .take()
}
async fn execute(db: &mut PgConnection, q: UpdateStatement) -> Result<PgQueryResult, ReadError> {
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args).execute(db).await?)
}
pub(super) async fn revise(
    db: &mut PgConnection,
    job: &str,
    version: i32,
    next: i32,
    commission: bool,
) -> Result<PgQueryResult, ReadError> {
    execute(db, price(commission, job, version, next)).await
}
pub(super) async fn reassign(
    db: &mut PgConnection,
    status: &str,
    job: &str,
    prior: &str,
    capacity: i32,
) -> Result<PgQueryResult, ReadError> {
    execute(db, assignment(status, job, prior, capacity)).await
}
pub(super) async fn update_many(
    db: &mut PgConnection,
    status: Option<&str>,
    jobs: &[String],
    values: Vec<i32>,
) -> Result<PgQueryResult, ReadError> {
    if jobs.len() != values.len() || values.iter().any(|v| *v < 1) {
        return Err(ReadError::Invalid);
    }
    execute(db, batch(status, jobs, values)).await
}
#[test]
fn separate_price_and_removal_pins() {
    use CapacityWrite::*;
    let keys = vec!["private-job".to_string()];
    for (kind, q) in [
        (Price, price(false, &keys[0], 3, 4)),
        (Commission, price(true, &keys[0], 7, 8)),
        (Defaults, batch(None, &keys, vec![4])),
        (Assignment, assignment("draft", &keys[0], "filled", 1)),
        (Dependents, batch(Some("published"), &keys, vec![3])),
    ] {
        assert_eq!(kind.signature(), statement(&q).0.0);
        assert!(!kind.signature().contains("private-job"));
    }
    assert_ne!(Price.signature(), Commission.signature());
    assert_ne!(Dependents.signature(), Defaults.signature());
}

pub(super) fn occupied<'a>(
    db: &'a mut PgConnection,
    source: super::single_capacity::Source,
    job: &str,
) -> futures_core::stream::BoxStream<'a, sqlx::Result<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(&source.retained_query(job));
    sqlx::query_with(sql, args).fetch(db)
}
