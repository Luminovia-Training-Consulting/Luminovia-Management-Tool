//! Permission-scoped meeting-link facts and locks.
use super::super::{DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Query};

pub(super) async fn visit_times(
    db: &mut PgConnection,
    key: &str,
    mut visit: impl FnMut(bool, Option<String>) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column(("t", "internal"))
            .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "ends_at")
            .from_as(("private", "start_meeting_target"), "t")
            .join_as(
                JoinType::LeftJoin,
                ("private", "start_meeting_times"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("t", "id")),
            )
            .and_where(Expr::col(("t", "id")).eq(uuid(key))),
    );
    let mut rows = sqlx::query_as_with::<_, (bool, Option<String>), _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (internal, end) = row?;
        visit(internal, end)?;
    }
    Ok(())
}

pub(super) enum Gate {
    Installation,
    Run,
    Platform,
    Organisation,
    Premium,
}
pub(super) async fn lock(db: &mut PgConnection, gate: Gate) -> Result<()> {
    let (table, column, lock) = match gate {
        Gate::Installation => ("start_link_installation", "singleton", LockType::Share),
        Gate::Run => ("start_link_run", "id", LockType::NoKeyUpdate),
        Gate::Platform => ("start_link_platform", "singleton", LockType::Share),
        Gate::Organisation => ("start_link_org", "id", LockType::Share),
        Gate::Premium => ("start_link_premium", "organisation_id", LockType::Share),
    };
    let (sql, args) = statement(
        Query::select()
            .column(column)
            .from(("private", table))
            .lock(lock),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn set_end(db: &mut PgConnection, end: &str) -> Result<()> {
    let (sql, args) = statement(Query::select().expr(Func::cust("set_config").args([
        Expr::val("luminovia.meeting_last_end"),
        Expr::val(end.to_owned()),
        Expr::val(true),
    ])));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn check_scope(db: &mut PgConnection) -> Result<()> {
    let run: Expr = Func::cust("current_setting")
        .arg("luminovia.start_run")
        .into();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "start_meeting_scope"))
            .and_where(Expr::col("id").eq(run.cast_as("uuid"))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn current(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(Option<String>, i32, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["url", "version", "company_platform"])
            .from(("private", "start_link_current"))
            .and_where(Expr::col("course_run_id").eq(uuid(key))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn write_current(
    db: &mut PgConnection,
    creating: bool,
    sql: &'static str,
    key: &str,
    url: &Option<String>,
    version: i32,
    company: bool,
    old: i32,
) -> Result<bool> {
    let query = sqlx::query(sql)
        .bind(key)
        .bind(url)
        .bind(version)
        .bind(company);
    let result = if creating {
        query.execute(db).await?
    } else {
        query.bind(old).execute(db).await?
    };
    Ok(result.rows_affected() == 1)
}
