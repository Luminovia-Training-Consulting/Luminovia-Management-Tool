//! Bound SQL for the dispatch history projection.
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn bookings(db: &mut PgConnection, job: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    sqlx::query("select c.id::text,lecturer_id::text,display_name,status,c.created_at::text,invoiced from private.dispatch_bookings c where job_id=$1::text::uuid order by c.created_at desc,c.id limit 50001")
        .bind(job).fetch_all(&mut *db).await
}

pub(super) async fn sessions(db: &mut PgConnection, job: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    sqlx::query("select claim_id::text,s.starts_at::text,s.ends_at::text,released_at::text from private.dispatch_sessions s where job_id=$1::text::uuid order by s.starts_at,s.ends_at limit 50001")
        .bind(job).fetch_all(&mut *db).await
}

pub(super) async fn events(db: &mut PgConnection, job: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    sqlx::query("select claim_id::text,event_type,e.created_at::text,reason from private.dispatch_events e where job_id=$1::text::uuid order by e.created_at,e.id limit 50001")
        .bind(job).fetch_all(db).await
}

pub(super) async fn price(db: &mut PgConnection, job: &str) -> Result<PgRow, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("total_amount"), "total_amount")
            .expr_as(text("gross_total_amount"), "gross_total_amount")
            .column("pricing_mode")
            .from(("private", "dispatch_prices"))
            .and_where(
                Expr::col("id").eq(Expr::val(job.to_owned()).cast_as("text").cast_as("uuid")),
            ),
    );
    sqlx::query_with(sql, args).fetch_one(db).await
}

pub(super) async fn capacity(db: &mut PgConnection, job: &str) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(
        "select id::text from private.dispatch_capacity where job_id=$1::text::uuid limit 50001",
    )
    .bind(job)
    .fetch_all(&mut *db)
    .await
}

pub(super) async fn handover(db: &mut PgConnection, id: &str) -> Result<PgRow, sqlx::Error> {
    sqlx::query("select job_id::text,lecturer_id::text,status,invoiced,emergency,job_status,billed,occupied,block,courses,staff from private.handover_claims where id=$1::text::uuid")
        .bind(id).fetch_one(db).await
}

pub(super) async fn attached(
    db: &mut PgConnection,
    job: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("class_id"), "class_id")
            .columns(["class_name", "meeting_url"])
            .from(("private", "dispatch_attached"))
            .and_where(
                Expr::col("job_id").eq(Expr::val(job.to_owned()).cast_as("text").cast_as("uuid")),
            ),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
