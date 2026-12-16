//! Bound operations for coursework teams, using the caller's connection.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn remove(db: &mut PgConnection, team: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "cw_assign_teams"))
            .and_where(Expr::col("id").eq(uuid(team))),
    );
    sqlx::query_with(sql, args).execute(db).await.map(|_| ())
}

pub(super) async fn attempted(db: &mut PgConnection, ids: &[String]) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "coursework_attempts"))
            .and_where(Expr::col("team_id").is_null())
            .and_where(crate::invoice_repository::builder::uuid_set("user_id", ids))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn enrolled(db: &mut PgConnection, ids: &[String]) -> Result<usize, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "cw_lock_enrolment"))
            .and_where(Expr::col("status").eq(Expr::Constant("enrolled".into())))
            .and_where(crate::invoice_repository::builder::uuid_set("user_id", ids))
            .order_by("user_id", sea_query::Order::Asc)
            .lock_shared(),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?.len())
}

pub(super) async fn other_team(
    db: &mut PgConnection,
    team: &str,
    ids: &[String],
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "coursework_members"))
            .and_where(Expr::col("team_id").ne(uuid(team)))
            .and_where(crate::invoice_repository::builder::uuid_set("user_id", ids))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn insert(
    db: &mut PgConnection,
    team: &str,
    key: &str,
    title: &str,
    due: Option<String>,
    limit: Option<i32>,
    rubric: Option<String>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "cw_assign_teams"))
            .columns([
                "id",
                "assignment_id",
                "title",
                "due_at",
                "version",
                "max_attempts",
                "rubric",
            ])
            .values_panic([
                uuid(team),
                uuid(key),
                Expr::val(title),
                Expr::val(due).cast_as("text").cast_as("timestamptz"),
                Expr::Constant(1.into()),
                Expr::val(limit),
                Expr::val(rubric).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await.map(|_| ())
}

pub(super) async fn update(
    db: &mut PgConnection,
    team: &str,
    title: &str,
    due: Option<String>,
    limit: Option<i32>,
    rubric: Option<String>,
    version: i32,
    expected: i32,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "cw_assign_teams"))
            .value("title", title)
            .value(
                "due_at",
                Expr::val(due).cast_as("text").cast_as("timestamptz"),
            )
            .value("max_attempts", limit)
            .value("rubric", Expr::val(rubric).cast_as("text").cast_as("jsonb"))
            .value("version", version)
            .and_where(Expr::col("id").eq(uuid(team)))
            .and_where(Expr::col("version").eq(expected)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn remove_members(db: &mut PgConnection, team: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "cw_assign_members"))
            .and_where(Expr::col("team_id").eq(uuid(team))),
    );
    sqlx::query_with(sql, args).execute(db).await.map(|_| ())
}

pub(super) async fn insert_members(
    db: &mut PgConnection,
    team: &str,
    key: &str,
    ids: Vec<String>,
) -> Result<(), sqlx::Error> {
    let select = Query::select()
        .expr(uuid(key))
        .expr(uuid(team))
        .expr(
            sea_query::Func::cust("pg_catalog.unnest")
                .arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
        )
        .take();
    let mut insert = Query::insert();
    insert
        .into_table(("private", "cw_assign_members"))
        .columns(["assignment_id", "team_id", "user_id"])
        .select_from(select)
        .expect("three member columns");
    let (sql, args) = statement(&insert);
    sqlx::query_with(sql, args).execute(db).await.map(|_| ())
}
