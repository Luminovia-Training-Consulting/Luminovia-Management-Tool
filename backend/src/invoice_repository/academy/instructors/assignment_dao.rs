use crate::invoice_repository::ReadError;
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::PgConnection;

use crate::invoice_repository::builder::statement;

pub(super) async fn advisory(db: &mut PgConnection, key: &str) -> Result<(), ReadError> {
    let (sql, args) = statement(
        Query::select().expr(
            Func::cust("pg_catalog.pg_advisory_xact_lock").arg(
                Func::cust("pg_catalog.hashtextextended")
                    .arg(Expr::val(key.to_owned()))
                    .arg(Expr::val(0i64)),
            ),
        ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn staff_target(db: &mut PgConnection) -> Result<(), ReadError> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_staff_target")),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)?;
    Ok(())
}

pub(super) async fn lock_course(db: &mut PgConnection) -> Result<(), ReadError> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_course_lock_run"))
            .lock(LockType::NoKeyUpdate),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ReadError::Denied)?;
    staff_target(db).await
}

pub(super) async fn create_position(
    db: &mut PgConnection,
    position: &str,
    claim: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_STAFF_POSITION)
        .bind(position)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_CREATED_ACADEMY_ASSIGN_JOB_SESSIONS,
    )
    .bind(position)
    .execute(&mut *db)
    .await?;
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_STAFF_CLAIM)
        .bind(claim)
        .execute(&mut *db)
        .await?;
    Ok(())
}

pub(super) async fn create_allocation(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query(crate::invoice_repository::business_activity::CREATED_ACADEMY_STAFF_ALLOCATION)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn slots(db: &mut PgConnection) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "starts_at")
            .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "ends_at")
            .from_as(("private", "academy_staff_target"), "t")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "academy_assign_job_sessions"),
                "s",
                Expr::col(("s", "job_id")).equals(("t", "position_id")),
            )
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
