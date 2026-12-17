//! Bound database operations for coursework assignment actions.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;
pub(super) async fn head(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(i32, Option<i32>)>, sqlx::Error> {
    let q = Query::select()
        .expr_as(Expr::col("version").cast_as("int"), "version")
        .expr(Expr::col("published_version"))
        .from(("private", "coursework_definitions"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("latest").or(Expr::col("version").equals("published_version")))
        .order_by("version", sea_query::Order::Desc)
        .limit(1)
        .take();
    let (s, a) = statement(&q);
    sqlx::query_as_with(s, a).fetch_optional(db).await
}
pub(super) async fn publish(db: &mut PgConnection, version: i32) -> Result<bool, sqlx::Error> {
    let q = Query::update()
        .table(("private", "cw_assign_tasks"))
        .value("published_version", version)
        .take();
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn extend(
    db: &mut PgConnection,
    key: &str,
    user: &str,
    version: i32,
    at: String,
) -> Result<(), sqlx::Error> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "cw_assign_extensions"))
            .columns(["assignment_id", "user_id", "version", "due_at"])
            .values_panic([
                uuid(key),
                uuid(user),
                Expr::val(version),
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            ]),
    );
    sqlx::query_with(s, a).execute(db).await.map(|_| ())
}
pub(super) async fn previous_attempt(
    db: &mut PgConnection,
    file: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "coursework_attempts"))
            .and_where(Expr::col("user_id").eq(sea_query::Func::cust("auth.uid")))
            .and_where(Expr::col("file_version_id").eq(uuid(file))),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn intake(
    db: &mut PgConnection,
    version: i32,
) -> Result<Option<String>, sqlx::Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("version_id"))
            .from(("private", "cw_submit_intake"))
            .and_where(Expr::col("assignment_version").eq(version)),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn file_name(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (s, a) = statement(
        Query::select()
            .column("original_name")
            .from(("private", "cw_submit_version"))
            .lock_shared(),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
/// Arguments for inserting a coursework submission attempt.
pub(super) struct SubmitAttemptArgs<'a> {
    pub(super) key: &'a str,
    pub(super) version: i32,
    pub(super) attempt: i32,
    pub(super) file: &'a str,
    pub(super) name: &'a str,
    pub(super) team: Option<String>,
    pub(super) rubric: Option<String>,
}

pub(super) async fn submit_attempt(
    db: &mut PgConnection,
    attempt: SubmitAttemptArgs<'_>,
) -> Result<String, sqlx::Error> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "cw_submit_attempt"))
            .columns([
                "assignment_id",
                "assignment_version",
                "user_id",
                "attempt_no",
                "file_version_id",
                "file_name",
                "team_id",
                "team_rubric",
            ])
            .values_panic([
                uuid(attempt.key),
                Expr::val(attempt.version),
                sea_query::Func::cust("auth.uid").into(),
                Expr::val(attempt.attempt),
                uuid(attempt.file),
                Expr::val(attempt.name),
                Expr::val(attempt.team).cast_as("text").cast_as("uuid"),
                Expr::val(attempt.rubric).cast_as("text").cast_as("jsonb"),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}
pub(super) async fn due(
    db: &mut PgConnection,
    key: &str,
    version: i32,
) -> Result<Option<String>, sqlx::Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("due_at"))
            .from(("private", "coursework_definitions"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(version)),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn bump(
    db: &mut PgConnection,
    next: i32,
    current: i32,
) -> Result<bool, sqlx::Error> {
    let q = Query::update()
        .table(("private", "cw_assign_tasks"))
        .value("current_version", next)
        .and_where(Expr::col("current_version").eq(current))
        .take();
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn at_assignment_limit(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "coursework_definitions"))
            .and_where(Expr::col("latest"))
            .limit(1)
            .offset(99),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn create_task(
    db: &mut PgConnection,
    key: &str,
    run: &str,
) -> Result<(), sqlx::Error> {
    let q = Query::insert()
        .into_table(("private", "cw_assign_tasks"))
        .columns(["id", "run_id", "current_version"])
        .values_panic([uuid(key), uuid(run), Expr::val(1)])
        .take();
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await.map(|_| ())
}
/// Arguments for inserting a coursework assignment definition.
pub(super) struct CreateDefinitionArgs<'a> {
    pub(super) key: &'a str,
    pub(super) version: i32,
    pub(super) title: &'a str,
    pub(super) instructions: &'a str,
    pub(super) due: String,
    pub(super) max: i32,
    pub(super) rubric: String,
}

pub(super) async fn create_definition(
    db: &mut PgConnection,
    definition: CreateDefinitionArgs<'_>,
) -> Result<(), sqlx::Error> {
    let q = Query::insert()
        .into_table(("private", "cw_assign_definitions"))
        .columns([
            "assignment_id",
            "version",
            "title",
            "instructions",
            "due_at",
            "max_attempts",
            "rubric",
        ])
        .values_panic([
            uuid(definition.key),
            Expr::val(definition.version),
            Expr::val(definition.title.to_owned()),
            Expr::val(definition.instructions.to_owned()),
            Expr::val(definition.due)
                .cast_as("text")
                .cast_as("timestamptz"),
            Expr::val(definition.max),
            Expr::val(definition.rubric)
                .cast_as("text")
                .cast_as("jsonb"),
        ])
        .take();
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await.map(|_| ())
}
