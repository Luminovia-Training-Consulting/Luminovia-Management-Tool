use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::PgConnection;

fn timestamp(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}

pub(super) async fn last_end(db: &mut PgConnection, run: &str) -> Result<Option<jiff::Timestamp>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "review_dates"))
            .and_where(Expr::col("course_run_id").eq(uuid(run))),
    );
    crate::invoice_repository::period::final_end(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn teacher(db: &mut PgConnection, run: &str, teacher: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "review_teachers"))
            .and_where(Expr::col("run_id").eq(uuid(run)))
            .and_where(Expr::col("id").eq(uuid(teacher)))
            .and_where(Expr::col("staff").eq(Expr::Constant(true.into()))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

/// Fields for inserting or updating a course review.
pub(super) struct SaveReviewArgs<'a> {
    pub(super) run: &'a str,
    pub(super) teacher: &'a str,
    pub(super) rating: i32,
    pub(super) comment: &'a str,
    pub(super) version: i32,
    pub(super) next: i32,
    pub(super) now: String,
}

pub(super) async fn save(
    db: &mut PgConnection,
    input: SaveReviewArgs<'_>,
) -> Result<Option<String>> {
    let (sql, args) = if input.version == 0 {
        statement(
            Query::insert()
                .into_table(("private", "evaluation_own"))
                .columns([
                    "reviewer_id",
                    "course_run_id",
                    "lecturer_id",
                    "rating",
                    "comment",
                ])
                .values_panic([
                    Func::cust("auth.uid").into(),
                    uuid(input.run),
                    uuid(input.teacher),
                    input.rating.into(),
                    input.comment.into(),
                ])
                .returning(Query::returning().expr(text("id"))),
        )
    } else {
        statement(
            Query::update()
                .table(("private", "evaluation_own"))
                .value("rating", input.rating)
                .value("comment", input.comment)
                .value("version", input.next)
                .value("deleted_at", Expr::Constant(Option::<String>::None.into()))
                .value("updated_at", timestamp(input.now))
                .and_where(Expr::col("course_run_id").eq(uuid(input.run)))
                .and_where(Expr::col("lecturer_id").eq(uuid(input.teacher)))
                .and_where(Expr::col("version").eq(input.version))
                .returning(Query::returning().expr(text("id"))),
        )
    };
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn locked_version(db: &mut PgConnection, id: &str) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "evaluation_own"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("deleted_at").is_null())
            .lock(LockType::Update),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn courses(
    db: &mut PgConnection,
    runs: Vec<&str>,
    limit: u64,
) -> Result<Vec<sqlx::postgres::PgRow>> {
    use sea_query::{Condition, extension::postgres::PgFunc};
    let (sql, args) = statement(
        Query::select()
            .expr_as(
                Expr::col(("review_teachers", "run_id")).cast_as("text"),
                "run_id",
            )
            .column(("review_courses", "title"))
            .expr_as(
                Expr::col(("review_teachers", "id")).cast_as("text"),
                "lecturer_id",
            )
            .column(("review_teachers", "display_name"))
            .expr_as(Expr::col(("review_mine", "id")).cast_as("text"), "id")
            .expr_as(
                Expr::col(("review_mine", "rating")).cast_as("int"),
                "rating",
            )
            .columns([
                ("review_mine", "comment"),
                ("review_mine", "version"),
                ("review_mine", "hidden"),
                ("review_mine", "moderation_reason"),
            ])
            .expr_as(
                Expr::col(("review_mine", "deleted_at")).is_not_null(),
                "deleted",
            )
            .from(("private", "review_teachers"))
            .inner_join(
                ("private", "review_courses"),
                Expr::col(("review_courses", "id")).equals(("review_teachers", "run_id")),
            )
            .left_join(
                ("private", "review_mine"),
                Condition::all()
                    .add(
                        Expr::col(("review_mine", "course_run_id"))
                            .equals(("review_teachers", "run_id")),
                    )
                    .add(
                        Expr::col(("review_mine", "lecturer_id")).equals(("review_teachers", "id")),
                    ),
            )
            .and_where(
                Expr::col(("review_teachers", "run_id")).eq(PgFunc::any(
                    Expr::val(runs.into_iter().map(str::to_owned).collect::<Vec<_>>())
                        .cast_as("text[]")
                        .cast_as("uuid[]"),
                )),
            )
            .limit(limit),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
