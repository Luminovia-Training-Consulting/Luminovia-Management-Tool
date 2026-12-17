//! Feedback and evaluation data. Only the owner's comment is projected by
//! the summary query. Other comments are fetched after a separate access check.
use super::LIMIT;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, UnionType};
use sqlx::{PgConnection, Result, postgres::PgRow};
pub(super) async fn people(
    db: &mut PgConnection,
    cursor: Option<&str>,
) -> Result<Vec<(String, String)>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .column("display_name")
        .from(("private", "feedback_people"));
    if let Some(key) = cursor {
        q.and_where(Expr::col("id").gt(uuid(key)));
    }
    let (s, a) = statement(q.order_by("id", Order::Asc).limit(512));
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn delivery(
    db: &mut PgConnection,
    user: &str,
    at: String,
) -> Result<Vec<(String, String, Option<i32>)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .expr(Expr::col("break_minutes").cast_as("int"))
            .from(("private", "feedback_delivery"))
            .and_where(Expr::col("lecturer_id").eq(uuid(user)))
            .and_where(
                Expr::col("ends_at").lte(Expr::val(at).cast_as("text").cast_as("timestamptz")),
            )
            .limit(LIMIT as u64),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn scores(
    db: &mut PgConnection,
    user: &str,
    cursor: Option<&str>,
) -> Result<Vec<(String, String, String, i32)>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .expr(text("run_id"))
        .expr(text("rater_role"))
        .expr(Expr::col("score").cast_as("int"))
        .from(("private", "feedback_scores"))
        .and_where(Expr::col("lecturer_id").eq(uuid(user)));
    if let Some(key) = cursor {
        q.and_where(Expr::col("id").gt(uuid(key)));
    }
    let (s, a) = statement(q.order_by("id", Order::Asc).limit(128));
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn last_end(
    db: &mut PgConnection,
    run: &str,
) -> super::Result<Option<jiff::Timestamp>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "evaluation_slots"))
            .and_where(Expr::col("course_run_id").eq(uuid(run))),
    );
    crate::invoice_repository::period::final_end(db, sqlx::query_with(s, a)).await
}
pub(super) async fn subjects(
    db: &mut PgConnection,
    run: &str,
) -> Result<Vec<(String, String, String)>> {
    let source = |kind: &'static str, table: &'static str, name: &'static str| {
        Query::select()
            .expr(Expr::Constant(kind.into()))
            .expr(text("id"))
            .column(name)
            .from(("private", table))
            .and_where(Expr::col("run_id").eq(uuid(run)))
            .to_owned()
    };
    let mut q = source("lecturer", "evaluation_lecturers", "display_name");
    q.union(
        UnionType::All,
        source("participant", "evaluation_participants", "display_name"),
    )
    .union(
        UnionType::All,
        source("class", "evaluation_classes", "name"),
    );
    let (s, a) = statement(
        Query::select()
            .column(sea_query::Asterisk)
            .from_subquery(q, "subjects")
            .limit(LIMIT as u64),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn ratings(db: &mut PgConnection, run: &str) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .columns([
                "subject_kind",
                "rater_role",
                "mine",
                "version",
                "display_name",
                "company",
                "class",
            ])
            .expr_as(text("subject_id"), "subject_id")
            .expr_as(Expr::col("score").cast_as("int"), "score")
            .expr_as(
                Expr::case(Expr::col("mine"), Expr::col("comment"))
                    .finally(Expr::Constant(None::<String>.into())),
                "own_comment",
            )
            .from(("private", "evaluation_ratings"))
            .and_where(Expr::col("run_id").eq(uuid(run)))
            .limit(LIMIT as u64),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) struct Target<'a> {
    pub run: &'a str,
    pub role: &'a str,
    pub kind: &'a str,
    pub id: &'a str,
}
pub(super) async fn comments(
    db: &mut PgConnection,
    t: Target<'_>,
    after: Option<&str>,
) -> Result<Vec<(String, String, i32)>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .column("comment")
        .expr(Expr::col("score").cast_as("int"))
        .from(("private", "evaluation_ratings"))
        .and_where(Expr::col("run_id").eq(uuid(t.run)))
        .and_where(Expr::col("rater_role").eq(t.role.to_owned()))
        .and_where(Expr::col("subject_kind").eq(t.kind.to_owned()))
        .and_where(Expr::col("subject_id").eq(uuid(t.id)));
    if let Some(id) = after {
        q.and_where(Expr::col("id").gt(uuid(id)));
    }
    let (s, a) = statement(q.order_by("id", Order::Asc).limit(26));
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn rate(
    db: &mut PgConnection,
    t: Target<'_>,
    score: i32,
    comment: &str,
    version: i32,
    expected: i32,
) -> Result<Option<(String, i32)>> {
    let table = ("private", "evaluation_rating");
    let returned = Query::returning().exprs([text("id"), Expr::col("version")]);
    let (s, a) = if expected == 0 {
        statement(
            Query::insert()
                .into_table(table)
                .columns([
                    "run_id",
                    "user_id",
                    "rater_role",
                    "subject_kind",
                    "subject_id",
                    "score",
                    "comment",
                ])
                .values_panic([
                    uuid(t.run),
                    Expr::from(Func::cust("auth.uid")),
                    Expr::val(t.role.to_owned()),
                    Expr::val(t.kind.to_owned()),
                    uuid(t.id),
                    Expr::val(score),
                    Expr::val(comment.to_owned()),
                ])
                .returning(returned),
        )
    } else {
        statement(
            Query::update()
                .table(table)
                .value("score", score)
                .value("comment", comment.to_owned())
                .value("version", version)
                .and_where(Expr::col("run_id").eq(uuid(t.run)))
                .and_where(Expr::col("rater_role").eq(t.role.to_owned()))
                .and_where(Expr::col("subject_kind").eq(t.kind.to_owned()))
                .and_where(Expr::col("subject_id").eq(uuid(t.id)))
                .and_where(Expr::col("version").eq(expected))
                .returning(returned),
        )
    };
    sqlx::query_as_with(s, a).fetch_optional(db).await
}
