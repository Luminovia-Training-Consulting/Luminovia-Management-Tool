use super::super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<(String, bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["jobs", "staff"])
            .from(("private", "work_actor")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn source_exists(db: &mut PgConnection, key: &str) -> Result<bool> {
    let select = Query::select()
        .column("id")
        .from(("private", "work_edit_sources"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(select)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn person_exists(db: &mut PgConnection, key: &str) -> Result<bool> {
    let select = Query::select()
        .column("id")
        .from(("private", "work_edit_people"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(select)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn lock_profile(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "work_edit_profile"))
            .lock_shared(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn lock_task(db: &mut PgConnection, key: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "work_edit_tasks"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn lock_creator(db: &mut PgConnection, me: &str) -> Result<()> {
    let hash = Func::cust("hashtextextended")
        .arg(format!("task:{me}"))
        .arg(0_i64);
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn existing(
    db: &mut PgConnection,
    client: &str,
) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("request_payload"), "request_payload")
            .from(("private", "work_edit_tasks"))
            .and_where(Expr::col("creator_id").eq(Func::cust("auth.uid")))
            .and_where(Expr::col("client_id").eq(uuid(client))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn history(
    db: &mut PgConnection,
    key: &str,
    before: Option<String>,
    after: String,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "work_edit_history"))
            .columns(["task_id", "actor_id", "before_state", "after_state"])
            .values_panic([
                uuid(key),
                Func::cust("auth.uid").into(),
                Expr::val(before).cast_as("text").cast_as("jsonb"),
                Expr::val(after).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn update_notice(
    db: &mut PgConnection,
    target: &str,
    key: &str,
    created: String,
) -> Result<u64> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "work_edit_notice"))
            .values([
                (
                    "created_at",
                    Expr::val(created).cast_as("text").cast_as("timestamptz"),
                ),
                ("read_at", Expr::null()),
            ])
            .and_where(Expr::col("user_id").eq(uuid(target)))
            .and_where(Expr::col("resource_id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn task(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<sqlx::postgres::PgRow>> {
    Ok(sqlx::query(crate::invoice_repository::work::ONE_TASK)
        .bind(key)
        .fetch_optional(db)
        .await?)
}

pub(super) struct TaskFields<'a> {
    pub(super) title: &'a str,
    pub(super) description: String,
    pub(super) state: String,
    pub(super) due: Option<String>,
    pub(super) time_zone: String,
    pub(super) scope: String,
    pub(super) target: &'a str,
}
pub(super) async fn update_task(
    db: &mut PgConnection,
    key: &str,
    f: TaskFields<'_>,
    version: i32,
    now: String,
) -> Result<bool> {
    Ok(
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_WORK_EDIT_TASKS)
            .bind(f.title)
            .bind(f.description)
            .bind(f.state)
            .bind(f.due)
            .bind(f.time_zone)
            .bind(f.scope)
            .bind(f.target)
            .bind(version)
            .bind(now)
            .bind(key)
            .fetch_optional(db)
            .await?
            .is_some(),
    )
}

pub(super) async fn create_task(
    db: &mut PgConnection,
    f: TaskFields<'_>,
    source: Option<String>,
    client: String,
    payload: String,
) -> Result<String> {
    Ok(
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_WORK_EDIT_TASKS)
            .bind(f.target)
            .bind(f.scope)
            .bind(f.title)
            .bind(f.description)
            .bind(f.state)
            .bind(f.due)
            .bind(f.time_zone)
            .bind(source)
            .bind(client)
            .bind(payload)
            .fetch_one(db)
            .await?,
    )
}
