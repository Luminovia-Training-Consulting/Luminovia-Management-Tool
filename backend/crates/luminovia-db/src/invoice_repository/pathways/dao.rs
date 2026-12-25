//! Programme data projections. Limit single-scope history to the newest
//! revision before transferring large JSON documents.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};
use serde_json::Value;
use sqlx::{Error, PgConnection, postgres::PgRow};
fn integer(name: &'static str) -> Expr {
    Expr::col(name).cast_as("int")
}
pub(super) async fn curriculum(
    db: &mut PgConnection,
) -> Result<Option<(i32, Option<String>)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(integer("revision"))
            .expr(text("curriculum"))
            .from(("private", "paths_curricula"))
            .order_by("revision", Order::Desc)
            .limit(1),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn members(
    db: &mut PgConnection,
    active_user: Option<&str>,
) -> Result<bool, Error> {
    let mut q = Query::select();
    q.expr(Expr::Constant(1.into()))
        .from(("private", "paths_members"))
        .limit(1);
    if let Some(user) = active_user {
        q.and_where(Expr::col("active"))
            .and_where(Expr::col("user_id").eq(uuid(user)));
    }
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
fn newest_exam() -> SelectStatement {
    Query::select()
        .expr_as(integer("exam_revision"), "exam_revision")
        .expr_as(integer("review_revision"), "review_revision")
        .column("title")
        .expr_as(text("questions"), "questions")
        .expr_as(text("points"), "points")
        .from(("private", "paths_exam"))
        .order_by("exam_revision", Order::Desc)
        .order_by("review_revision", Order::Desc)
        .limit(1)
        .take()
}
pub(super) async fn exam(db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(&newest_exam());
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn decision(
    db: &mut PgConnection,
    pin: i32,
    skill: &str,
) -> Result<Option<PgRow>, Error> {
    let mut q = Query::select();
    q.expr_as(integer("revision"), "revision")
        .column("evidence_note");
    for key in [
        "level_id",
        "quiz_id",
        "assignment_evidence",
        "text_exam_evidence",
    ] {
        q.expr_as(text(key), key);
    }
    let (sql, args) = statement(
        q.from(("private", "paths_decisions"))
            .and_where(Expr::col("pin_revision").eq(pin))
            .and_where(Expr::col("competency_id").eq(uuid(skill)))
            .order_by("revision", Order::Desc)
            .limit(1),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) struct Decision<'a> {
    pub run: &'a str,
    pub pin: i32,
    pub user: &'a str,
    pub skill: &'a str,
    pub revision: i32,
    pub level: &'a str,
    pub note: &'a str,
    pub quiz: Option<String>,
    pub assignment: Value,
    pub exam: Value,
}
pub(super) async fn save_decision(db: &mut PgConnection, d: Decision<'_>) -> Result<(), Error> {
    let evidence = |v: Value| {
        Expr::val((!v.is_null()).then(|| v.to_string()))
            .cast_as("text")
            .cast_as("jsonb")
    };
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "path_skill_decisions"))
            .columns([
                "run_id",
                "pin_revision",
                "user_id",
                "competency_id",
                "revision",
                "level_id",
                "evidence_note",
                "quiz_attempt_id",
                "created_by",
                "assignment_evidence",
                "text_exam_evidence",
            ])
            .values_panic([
                uuid(d.run),
                Expr::val(d.pin),
                uuid(d.user),
                uuid(d.skill),
                Expr::val(d.revision),
                uuid(d.level),
                Expr::val(d.note.to_owned()),
                Expr::val(d.quiz).cast_as("text").cast_as("uuid"),
                crate::invoice_repository::builder::auth_uid(),
                evidence(d.assignment),
                evidence(d.exam),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn definition(
    db: &mut PgConnection,
    key: &str,
    head: i32,
) -> Result<Option<(i32, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(integer("revision"))
            .expr(text("content"))
            .from(("private", "paths_definitions"))
            .and_where(Expr::col("framework_id").eq(uuid(key)))
            .and_where(Expr::col("revision").eq(head)),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn framework(db: &mut PgConnection, key: &str) -> Result<Option<i32>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(integer("revision"))
            .from(("private", "path_skill_framework"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("archived").not())
            .lock_shared(),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn lock_course(
    db: &mut PgConnection,
    position: i32,
) -> Result<Option<String>, Error> {
    let step = Query::select()
        .column("course_id")
        .from(("private", "paths_steps"))
        .and_where(Expr::col("position").eq(position))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "path_lock_run"))
            .and_where(Expr::col("id").eq(Expr::from(step)))
            .lock_shared(),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn lock_courses(db: &mut PgConnection) -> Result<usize, Error> {
    let steps = Query::select()
        .column("course_id")
        .from(("private", "paths_steps"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "path_lock_run"))
            .and_where(Expr::col("id").in_subquery(steps))
            .order_by("id", Order::Asc)
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len())
}
pub(super) async fn exception(
    db: &mut PgConnection,
    position: i32,
) -> Result<Option<(i32, bool, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(integer("revision"))
            .columns(["active", "reason"])
            .from(("private", "path_write_exceptions"))
            .and_where(Expr::col("position").eq(position))
            .order_by("revision", Order::Desc)
            .limit(1),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn class_page(
    db: &mut PgConnection,
    cursor: Option<&str>,
) -> Result<Vec<(String, String)>, Error> {
    let mut q = Query::select();
    q.expr(text("user_id"))
        .expr(text("class_id"))
        .from(("private", "paths_members"))
        .and_where(Expr::col("active"))
        .and_where(Expr::col("class_id").is_not_null());
    if let Some(after) = cursor {
        q.and_where(Expr::col("user_id").gt(uuid(after)));
    }
    let (sql, args) = statement(q.order_by("user_id", Order::Asc).limit(500));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn cohort(
    db: &mut PgConnection,
    term: &str,
    offset: i32,
) -> Result<Vec<(String, String)>, Error> {
    let name = Func::lower(Expr::col("display_name"));
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .column("display_name")
            .from(("private", "paths_members"))
            .and_where(Expr::col("active"))
            .and_where(
                Expr::from(
                    Func::cust("pg_catalog.strpos")
                        .arg(name.clone())
                        .arg(term.to_owned()),
                )
                .gt(Expr::Constant(0.into())),
            )
            .order_by_expr(name.into(), Order::Asc)
            .order_by("user_id", Order::Asc)
            .limit(31)
            .offset(offset as u64),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
#[test]
fn exam_head_prefers_exam_then_review() {
    let (sql, _) = statement(&newest_exam());
    assert!(
        sql.0
            .contains(r#"ORDER BY "exam_revision" DESC, "review_revision" DESC LIMIT"#)
    );
}
