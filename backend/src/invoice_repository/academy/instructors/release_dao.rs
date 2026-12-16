use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::IntoArguments;

pub(super) async fn allocation(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("instructor_id"), "instructor_id")
            .expr_as(text("job_id"), "job_id")
            .from(("private", "academy_staff_link")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn lock_teacher(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_staff_teacher_lock"))
            .lock_shared(),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await?;
    Ok(())
}

pub(super) async fn previous(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .column("reason")
            .from(("private", "academy_release_requests")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn position(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "academy_staff_position"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn claim_status(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("status")
            .from(("private", "academy_staff_claim"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn check_future(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("starts_at"), "starts_at")
            .from(("private", "academy_staff_sessions"))
            .and_where(Expr::col("starts_at").is_not_null()),
    );
    crate::invoice_repository::period::future_session_start(
        db,
        sqlx::query_with(sql, args.into_arguments()),
    )
    .await?;
    Ok(())
}

pub(super) async fn release_claim(db: &mut PgConnection) -> Result<()> {
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_STAFF_CLAIM)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn release_sessions(db: &mut PgConnection, at: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_staff_sessions"))
            .value(
                "released_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("released_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn release_position(db: &mut PgConnection, capacity: i32) -> Result<()> {
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_STAFF_POSITION,
    )
    .bind(capacity)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn release_allocation(db: &mut PgConnection, at: &str) -> Result<()> {
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ACADEMY_STAFF_ALLOCATION,
    )
    .bind(at)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn clear_legacy_owner(
    db: &mut PgConnection,
    room: &str,
    teacher: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_staff_room"))
            .value("owner_id", Expr::null())
            .and_where(Expr::col("id").eq(uuid(room)))
            .and_where(Expr::col("owner_id").eq(uuid(teacher))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn record_request(db: &mut PgConnection, reason: &str) -> Result<()> {
    let select = Query::select()
        .columns(["actor_id", "request_id", "claim_id"])
        .expr(Expr::val(reason.to_owned()))
        .from(("private", "academy_staff_target"))
        .to_owned();
    let mut insert = Query::insert();
    insert
        .into_table(("private", "academy_release_requests"))
        .columns(["actor_id", "request_id", "claim_id", "reason"])
        .select_from(select)
        .map_err(|_| super::super::INVALID)?;
    let (sql, args) = statement(&insert);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
