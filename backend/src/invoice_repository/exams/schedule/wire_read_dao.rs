use super::{BAD, INVALID, PgConnection, Result, TimeZone, stamp};
use crate::invoice_repository::builder::{statement, text};
use sea_query::Query;

pub(super) async fn days(
    db: &mut PgConnection,
) -> Result<(TimeZone, jiff::Timestamp, jiff::Timestamp)> {
    let (sql, args) = statement(
        Query::select()
            .column("time_zone")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "timed_days")),
    );
    let mut days = sqlx::query_as_with::<_, (String, String, String), _>(sql, args).fetch(db);
    let (zone, first, last) = std::future::poll_fn(|cx| days.as_mut().poll_next(cx))
        .await
        .ok_or(BAD)??;
    let mut first = stamp(&first)?;
    let mut last = stamp(&last)?;
    while let Some(row) = std::future::poll_fn(|cx| days.as_mut().poll_next(cx)).await {
        let (name, opens, closes) = row?;
        if name != zone {
            return Err(INVALID);
        }
        first = first.min(stamp(&opens)?);
        last = last.max(stamp(&closes)?);
    }
    Ok((TimeZone::get(&zone).map_err(|_| INVALID)?, first, last))
}

fn settings_statement(run: &str) -> sea_query::WithQuery {
    use crate::invoice_repository::{
        activity_dao::{business, business_write},
        builder::uuid,
    };
    use sea_query::{Expr, Func};
    let write = Query::insert()
        .into_table(("private", "timed_schedule_settings"))
        .columns(["run_id", "required", "version", "updated_by"])
        .values_panic([
            uuid(run),
            Expr::Constant(true.into()),
            Expr::Constant(1.into()),
            Func::cust("auth.uid").into(),
        ])
        .returning(Query::returning().exprs([Expr::col("run_id")]))
        .take();
    business_write(
        write,
        business(
            "course_exam_settings",
            "created",
            Expr::col(("c", "run_id")),
        ),
        None,
    )
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn settings_activity_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> =
        LazyLock::new(|| crate::invoice_repository::activity_dao::wire(settings_statement("")));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("private.course_exam_settings", "run_id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn create_settings(db: &mut PgConnection, run: &str) -> Result<()> {
    let (sql, args) = statement(&settings_statement(run));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
