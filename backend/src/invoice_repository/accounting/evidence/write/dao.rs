use super::{INVALID, PgConnection, Result, STALE, Value};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};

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
            .and_where(Expr::col("actor_id").eq(Func::cust("auth.uid")))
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
                Func::cust("auth.uid").into(),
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
                Func::cust("auth.uid").into(),
                Expr::val(event.to_owned()),
                Expr::val(note.to_owned()),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) struct Submission<'a> {
    pub(super) revision: i32,
    pub(super) outcome: &'a str,
    pub(super) start: Option<String>,
    pub(super) end: Option<String>,
    pub(super) zone: &'a str,
    pub(super) notes: &'a str,
    pub(super) reason: &'a str,
    pub(super) scheduled_start: &'a str,
    pub(super) scheduled_end: &'a str,
}

pub(super) async fn insert_submission(
    db: &mut PgConnection,
    key: &str,
    s: Submission<'_>,
) -> Result<String> {
    Ok(
        sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_EVIDENCE_WRITE_SUB,
        )
        .bind(key)
        .bind(s.revision)
        .bind(s.outcome)
        .bind(s.start)
        .bind(s.end)
        .bind(s.zone)
        .bind(s.notes)
        .bind(s.reason)
        .bind(s.scheduled_start)
        .bind(s.scheduled_end)
        .fetch_one(db)
        .await?,
    )
}

pub(super) async fn draft(
    db: &mut PgConnection,
    key: &str,
    draft: String,
    version: i32,
) -> Result<()> {
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_EVIDENCE_WRITE_RECORD,
    )
    .bind(key)
    .bind(draft)
    .bind(version)
    .bind(crate::invoice_repository::period::write_time())
    .fetch_optional(db)
    .await?
    .ok_or(STALE)?;
    Ok(())
}
pub(super) async fn transition(
    db: &mut PgConnection,
    key: &str,
    state: &str,
    submission: &str,
    version: i32,
) -> Result<()> {
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_EVIDENCE_WRITE_RECORD_2,
    )
    .bind(key)
    .bind(state)
    .bind(submission)
    .bind(version)
    .bind(crate::invoice_repository::period::write_time())
    .fetch_optional(db)
    .await?
    .ok_or(STALE)?;
    Ok(())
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
