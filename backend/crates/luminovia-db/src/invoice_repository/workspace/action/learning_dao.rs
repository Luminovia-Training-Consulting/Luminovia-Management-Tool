use super::{Change, PgConnection, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use sqlx::postgres::PgRow;

pub(super) async fn acknowledge(db: &mut PgConnection, resource: &str) -> Result<()> {
    let table = ("private", "ws_edit_ack");
    let existing = Query::select()
        .column("resource_id")
        .from(table)
        .and_where(Expr::col("resource_id").eq(uuid(resource)))
        .take();
    let source = Query::select()
        .expr(uuid(resource))
        .expr(crate::invoice_repository::builder::auth_uid())
        .and_where(Expr::exists(existing).not())
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(table)
            .columns(["resource_id", "user_id"])
            .select_from_checked(source),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn advance_quiz(
    db: &mut PgConnection,
    c: &Change<'_>,
    next: i32,
) -> Result<Option<i32>> {
    let table = ("private", "ws_edit_quiz");
    let existing = Query::select().column("version").from(table).take();
    let source = Query::select()
        .expr(uuid(c.run))
        .and_where(Expr::exists(existing).not())
        .take();
    let (sql, args) = statement(
        Query::insert()
            .into_table(table)
            .columns(["run_id"])
            .select_from_checked(source),
    );
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    let (sql, args) = statement(
        Query::update()
            .table(table)
            .value("version", next)
            .and_where(Expr::col("version").eq(c.expected))
            .returning_col("version"),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn submit(
    db: &mut PgConnection,
    c: &Change<'_>,
    request: &str,
    answers: String,
    score: i32,
    passed: bool,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_attempt"))
            .columns([
                "run_id",
                "quiz_version",
                "user_id",
                "request_id",
                "answers",
                "score",
                "passed",
            ])
            .values_panic([
                uuid(c.run),
                Expr::val(c.expected),
                crate::invoice_repository::builder::auth_uid(),
                uuid(request),
                Expr::val(answers).cast_as("text").cast_as("jsonb"),
                Expr::val(score),
                Expr::val(passed),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    let target = sqlx::query_scalar_with(sql, args)
        .fetch_one(&mut *db)
        .await?;
    let (sql, args) =
        statement(Query::delete().from_table(("private", "learning_effect_accepted_quiz_draft")));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(target)
}
pub(super) async fn lock_resource(
    db: &mut PgConnection,
    audience: &str,
) -> Result<Option<(String, String, bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("ownership_kind"))
            .expr(Expr::col("created_by").eq(crate::invoice_repository::builder::auth_uid()))
            .expr(Expr::col("removed_at").is_not_null())
            .from(("private", "ws_lock_resource"))
            .and_where(Expr::col("audience").eq(audience))
            .lock(LockType::Update),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn policy(db: &mut PgConnection) -> Result<Option<(i32, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["version", "scheme"])
            .expr(text("bands"))
            .from(("private", "ws_edit_policies"))
            .order_by("version", Order::Desc)
            .limit(1),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn last_grade(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column("revision")
            .expr_as(text("attempt_id"), "id")
            .column("quiz_version")
            .expr_as(Expr::col("source_score"), "score")
            .expr_as(Expr::col("source_passed"), "passed")
            .from(("private", "ws_edit_grades"))
            .order_by("revision", Order::Desc)
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) struct Grade<'a> {
    pub user: &'a str,
    pub revision: i32,
    pub attempt: &'a str,
    pub quiz_version: i32,
    pub score: i32,
    pub passed: bool,
    pub percent: Option<i32>,
    pub label: Option<&'a str>,
    pub reason: Option<&'a str>,
}
pub(super) async fn record_grade(
    db: &mut PgConnection,
    c: &Change<'_>,
    grade: Grade<'_>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "ws_edit_grades"))
            .columns([
                "run_id",
                "user_id",
                "revision",
                "attempt_id",
                "quiz_version",
                "source_score",
                "source_passed",
                "policy_version",
                "grade_percent",
                "grade_label",
                "correction_reason",
                "created_by",
            ])
            .values_panic([
                uuid(c.run),
                uuid(grade.user),
                Expr::val(grade.revision),
                uuid(grade.attempt),
                Expr::val(grade.quiz_version),
                Expr::val(grade.score),
                Expr::val(grade.passed),
                Expr::val(c.expected),
                Expr::val(grade.percent),
                Expr::val(grade.label.map(str::to_owned)),
                Expr::val(grade.reason.map(str::to_owned)),
                crate::invoice_repository::builder::auth_uid(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
