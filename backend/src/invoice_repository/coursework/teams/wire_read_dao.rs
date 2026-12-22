//! Bound operations for coursework teams, using the caller's connection.
use crate::invoice_repository::builder::SelectFromChecked as _;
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

/// Arguments for updating a coursework team.
pub(super) struct UpdateTeamArgs<'a> {
    pub(super) team: &'a str,
    pub(super) title: &'a str,
    pub(super) due: Option<String>,
    pub(super) limit: Option<i32>,
    pub(super) rubric: Option<String>,
    pub(super) version: i32,
    pub(super) expected: i32,
}

pub(super) async fn update(
    db: &mut PgConnection,
    args_in: UpdateTeamArgs<'_>,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "cw_assign_teams"))
            .value("title", args_in.title)
            .value(
                "due_at",
                Expr::val(args_in.due)
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .value("max_attempts", args_in.limit)
            .value(
                "rubric",
                Expr::val(args_in.rubric).cast_as("text").cast_as("jsonb"),
            )
            .value("version", args_in.version)
            .and_where(Expr::col("id").eq(uuid(args_in.team)))
            .and_where(Expr::col("version").eq(args_in.expected)),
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
        .select_from_checked(select);
    let (sql, args) = statement(&insert);
    sqlx::query_with(sql, args).execute(db).await.map(|_| ())
}
