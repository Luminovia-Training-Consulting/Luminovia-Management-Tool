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

fn update_query(enabled: bool) -> WithQuery {
    let q = Query::update()
        .table(("private", "cw_settings_intake"))
        .value("enabled", enabled)
        .take();
    crate::invoice_repository::activity_dao::revised_by(
        q,
        "course_submission_settings",
        "cw_settings_intake",
        "run_id",
        Expr::Constant(1.into()),
    )
}
pub(super) async fn update_settings(
    db: &mut PgConnection,
    enabled: bool,
) -> sqlx::Result<sqlx::postgres::PgQueryResult> {
    let (s, a) = statement(&update_query(enabled));
    sqlx::query_with(s, a).execute(db).await
}
fn withdraw_query(at: String) -> WithQuery {
    use sea_query::{ExprTrait, JoinType};
    let view = "act_cw_remove_file";
    let q = Query::update()
        .table(("private", view))
        .value(
            "withdrawn_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("withdrawn_at").is_null())
        .returning_all()
        .take();
    // The audit resource is the run, but only the file version identifies
    // the previous row. The null guard ensures this timestamp changed.
    let mut events = business("course_submissions", "updated", Expr::col(("c", "run_id")));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", view),
            "old",
            Expr::col(("c", "version_id")).equals(("old", "version_id")),
        )
        .and_where(
            Expr::col(("old", "withdrawn_at"))
                .is_null()
                .and(Expr::col(("c", "withdrawn_at")).is_not_null()),
        );
    business_write(
        q,
        events,
        Some(Query::select().expr(Expr::Constant(1.into())).take()),
    )
}
pub(super) async fn withdraw(
    db: &mut PgConnection,
    at: String,
) -> sqlx::Result<sqlx::postgres::PgQueryResult> {
    let (s, a) = statement(&withdraw_query(at));
    sqlx::query_with(s, a).execute(db).await
}
pub fn withdraw_submission_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(withdraw_query(String::new())));
    SQL.as_str()
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn submission_intake_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        [
            wire(settings_statement("", false)),
            wire(update_query(false)),
        ]
    });
    static COMMANDS: LazyLock<[&str; 3]> =
        LazyLock::new(|| [&SQL[0], &SQL[1], withdraw_submission_signature()]);
    static HOOKS: LazyLock<[Hook; 2]> = LazyLock::new(|| {
        [
            (
                "private.course_submission_settings",
                "run_id",
                "all",
                &COMMANDS[..2],
            ),
            (
                "private.course_submissions",
                "run_id",
                "all",
                &COMMANDS[2..],
            ),
        ]
    });
    &*HOOKS
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn withdrawal_is_scoped_to_one_not_yet_withdrawn_file() {
        let q = wire(withdraw_query("at".into()));
        assert_eq!(q, withdraw_submission_signature());
        assert!(q.contains("WHERE \"withdrawn_at\" IS NULL"));
        assert!(q.contains("\"c\".\"version_id\" = \"old\".\"version_id\""));
        assert_eq!(wire(update_query(true)), submission_intake_hooks()[0].3[1]);
    }
}
