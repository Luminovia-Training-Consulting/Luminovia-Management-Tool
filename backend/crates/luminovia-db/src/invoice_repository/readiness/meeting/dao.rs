//! Permission-scoped meeting-link facts and locks.
use super::super::{DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Query, WithQuery};
use std::sync::LazyLock;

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

fn write(
    creating: bool,
    key: &str,
    url: Option<String>,
    version: i32,
    company: bool,
    old: i32,
) -> WithQuery {
    use crate::invoice_repository::readiness::activity_dao::{business, business_write};
    let action = if creating { "created" } else { "updated" };
    let events = business(
        "course_meeting_links",
        action,
        Expr::col(("c", "course_run_id")),
    );
    if creating {
        business_write(
            Query::insert()
                .into_table(("private", "start_link_current"))
                .columns(["course_run_id", "url", "version", "company_platform"])
                .values_panic([
                    uuid(key),
                    Expr::val(url),
                    Expr::val(version),
                    Expr::val(company),
                ])
                .returning_col("course_run_id")
                .take(),
            events,
            None,
        )
    } else {
        business_write(
            Query::update()
                .table(("private", "start_link_current"))
                .value("url", url)
                .value("version", version)
                .value("company_platform", company)
                .and_where(Expr::col("course_run_id").eq(uuid(key)))
                .and_where(Expr::col("version").eq(old))
                .returning_col("course_run_id")
                .take(),
            events,
            None,
        )
    }
}

pub(in crate::invoice_repository) fn signatures() -> &'static [&'static str] {
    use crate::invoice_repository::readiness::activity_dao::wire;
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [
            wire(write(true, "", None, 0, false, 0)),
            wire(write(false, "", None, 0, false, 0)),
        ]
    });
    static LIST: LazyLock<[&str; 2]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    &*LIST
}

pub(super) async fn write_current(
    db: &mut PgConnection,
    creating: bool,
    key: &str,
    url: &Option<String>,
    version: i32,
    company: bool,
    old: i32,
) -> Result<bool> {
    let (sql, args) = statement(&write(creating, key, url.clone(), version, company, old));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
