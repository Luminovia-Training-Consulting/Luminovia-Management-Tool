//! Audited course assignments share their signatures with the installer.

use crate::invoice_repository::builder::{statement, uuid};
use crate::invoice_repository::jobs::change_activity_dao as changes_dao;
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, Result};

pub(super) use changes_dao::Amendment;
pub(super) async fn amend(db: &mut PgConnection, a: Amendment<'_>) -> Result<String> {
    a.insert().save(db).await
}
pub(super) use crate::invoice_repository::jobs::job_revision_dao::{Details, Price};
pub(super) async fn revise(
    db: &mut PgConnection,
    job: &str,
    life: i32,
    terms: i32,
    capacity: i32,
    details: Option<&Details<'_>>,
) -> Result<bool> {
    Ok(crate::invoice_repository::jobs::job_revision_dao::replan(
        job, life, terms, capacity, details,
    )
    .apply(db)
    .await?
        == 1)
}
pub(super) async fn relocate(db: &mut PgConnection, run: &str, location: &str) -> Result<()> {
    crate::invoice_repository::jobs::decision_dao::relocate(run, location)
        .apply(db)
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
    crate::invoice_repository::jobs::author_dao::ready(
        false,
        run,
        location,
        revision.as_ref().map(|(v, t)| (*v, t.as_str(), None)),
    )
    .apply(db)
    .await?;
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "replan_ready_events"))
            .columns(["course_run_id", "actor_id", "action", "details"])
            .values_panic([
                uuid(run),
                Expr::from(Func::cust("auth.uid")),
                Expr::Constant("assignment_amendment".into()),
                Expr::val(details).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
