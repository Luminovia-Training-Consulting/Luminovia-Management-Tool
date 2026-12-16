use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
};
use sea_query::{Expr, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

fn settings_statement(run: &str, enabled: bool) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "cw_settings_intake"))
        .columns(["run_id", "enabled"])
        .values_panic([uuid(run), Expr::val(enabled)])
        .returning_col("run_id")
        .take();
    business_write(
        write,
        business(
            "course_submission_settings",
            "created",
            Expr::col(("c", "run_id")),
        ),
        None,
    )
}

pub(super) async fn create_settings(
    db: &mut PgConnection,
    run: &str,
    enabled: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&settings_statement(run, enabled));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub fn submission_intake_hooks() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
)] {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(settings_statement("", false)));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[(&str, &str, &str, &[&str]); 1]> = LazyLock::new(|| {
        [(
            "private.course_submission_settings",
            "run_id",
            "all",
            &*COMMANDS,
        )]
    });
    &*HOOKS
}
