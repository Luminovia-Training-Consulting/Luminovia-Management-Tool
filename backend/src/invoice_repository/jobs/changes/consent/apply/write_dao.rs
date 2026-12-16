//! Changes to audited course assignments use the exact activity journal
//! statements shared with the installer. Keep all bind order local to this DAO.
use crate::activity_facts_sql as facts;
use crate::invoice_repository::{
    builder::{statement, uuid},
    business_activity as activity,
};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, Result};

pub(super) struct Amendment<'a> {
    pub claim: &'a str,
    pub change: &'a str,
    pub version: i32,
    pub original: String,
    pub proposed: String,
    pub manager: &'a str,
    pub teacher: &'a str,
    pub direct: bool,
}
pub(super) async fn amend(db: &mut PgConnection, a: Amendment<'_>) -> Result<String> {
    sqlx::query_scalar(activity::CREATED_REPLAN_AMENDMENTS)
        .bind(a.claim)
        .bind(a.change)
        .bind(a.version)
        .bind(a.original)
        .bind(a.proposed)
        .bind(a.manager)
        .bind(a.teacher)
        .bind(if a.direct {
            "staff_correction"
        } else {
            "consented"
        })
        .fetch_one(db)
        .await
}
pub(super) struct Price<'a> {
    pub unit: &'a str,
    pub amount: String,
    pub total: String,
}
pub(super) struct Details<'a> {
    pub location: &'a str,
    pub scope: &'a str,
    pub terms: &'a str,
    pub price: Option<Price<'a>>,
}
pub(super) async fn revise(
    db: &mut PgConnection,
    job: &str,
    life: i32,
    terms: i32,
    capacity: i32,
    details: Option<&Details<'_>>,
) -> Result<bool> {
    let sql = match details {
        None => activity::REVIEWED_UPDATED_REPLAN_JOBS,
        Some(d) if d.price.is_none() => activity::REVIEWED_UPDATED_REPLAN_JOBS_2,
        Some(_) => activity::REVIEWED_UPDATED_REPLAN_JOBS_3,
    };
    let mut q = sqlx::query(sql).bind(job).bind(life).bind(terms);
    if let Some(d) = details {
        q = q.bind(d.location).bind(d.scope).bind(d.terms);
        if let Some(price) = &d.price {
            q = q.bind(price.unit).bind(&price.amount).bind(&price.total);
        }
    }
    Ok(q.bind(capacity).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn relocate(db: &mut PgConnection, run: &str, location: &str) -> Result<()> {
    sqlx::query(activity::REVIEWED_UPDATED_REPLAN_RUNS)
        .bind(location)
        .bind(run)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn readiness(
    db: &mut PgConnection,
    run: &str,
    location: &str,
    revision: Option<(i32, String)>,
    details: String,
) -> Result<()> {
    if let Some((version, at)) = revision {
        sqlx::query(facts::REPLAN_UPDATE)
            .bind(location)
            .bind(version)
            .bind(at)
            .execute(&mut *db)
            .await?;
    } else {
        sqlx::query(facts::REPLAN_INSERT)
            .bind(run)
            .bind(location)
            .execute(&mut *db)
            .await?;
    }
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "replan_ready_events"))
            .columns(["course_run_id", "actor_id", "action", "details"])
            .values_panic([
                uuid(run).into(),
                Expr::from(Func::cust("auth.uid")).into(),
                Expr::Constant("assignment_amendment".into()).into(),
                Expr::val(details).cast_as("text").cast_as("jsonb").into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
