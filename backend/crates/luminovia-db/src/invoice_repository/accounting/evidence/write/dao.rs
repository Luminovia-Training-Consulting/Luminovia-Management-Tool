use super::{INVALID, PgConnection, Result, STALE, Value};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, OnConflict, Query};

pub(super) async fn lock_record(db: &mut PgConnection) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("session_id")
            .from(("private", "evidence_write_record"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn lock_claim(db: &mut PgConnection) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "evidence_write_claim"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn lock_slot(db: &mut PgConnection) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "evidence_write_slot"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}

pub(super) async fn prior(db: &mut PgConnection, req: &str) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("payload"))
            .expr(text("result"))
            .from(("private", "evidence_write_ops"))
            .and_where(Expr::col("actor_id").eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(Expr::col("request_id").eq(uuid(req))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn save_ops(
    db: &mut PgConnection,
    req: &str,
    operation: &Value,
    result: &Value,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "evidence_write_ops"))
            .columns(["actor_id", "request_id", "payload", "result"])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                uuid(req),
                Expr::val(operation.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
                Expr::val(result.to_string())
                    .cast_as("text")
                    .cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn save_event(
    db: &mut PgConnection,
    key: &str,
    submission: &str,
    event: &str,
    note: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "evidence_write_event"))
            .columns(["session_id", "submission_id", "actor_id", "action", "note"])
            .values_panic([
                uuid(key),
                uuid(submission),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(event.to_owned()),
                Expr::val(note.to_owned()),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) use crate::invoice_repository::accounting::activity_dao::Submission;
use crate::invoice_repository::{
    accounting::activity_dao::{self, Change},
    period::write_time,
};
pub(super) async fn insert_submission(
    db: &mut PgConnection,
    key: &str,
    s: Submission<'_>,
) -> Result<String> {
    let (sql, args) = statement(&activity_dao::submission(key, s));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
async fn change(db: &mut PgConnection, key: &str, version: i32, change: Change<'_>) -> Result<()> {
    let (sql, args) = statement(&activity_dao::delivery(key, version, write_time(), change));
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(STALE)?;
    Ok(())
}
pub(super) async fn draft(
    db: &mut PgConnection,
    key: &str,
    draft: String,
    version: i32,
) -> Result<()> {
    change(db, key, version, Change::Draft(draft)).await
}
pub(super) async fn transition(
    db: &mut PgConnection,
    key: &str,
    state: &str,
    submission: &str,
    version: i32,
) -> Result<()> {
    change(
        db,
        key,
        version,
        Change::Transition {
            status: state,
            submission,
        },
    )
    .await
}
pub(super) async fn notify_reviewers(db: &mut PgConnection, event: &str) -> Result<()> {
    let rows = Query::select()
        .column("id")
        .expr(Expr::Constant("delivery_submitted".into()))
        .expr(uuid(event))
        .from(("private", "evidence_reviewers"))
        .to_owned();
    let mut insert = Query::insert();
    insert
        .into_table(("private", "evidence_write_notify"))
        .columns(["user_id", "kind", "resource_id"])
        .select_from(rows)
        .map_err(|_| INVALID)?;
    let (sql, args) = statement(insert.on_conflict(OnConflict::new().do_nothing().to_owned()));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn notify_lecturer(
    db: &mut PgConnection,
    user: &str,
    kind: String,
    event: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "evidence_write_notify"))
            .columns(["user_id", "kind", "resource_id"])
            .values_panic([uuid(user), Expr::val(kind), uuid(event)])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
