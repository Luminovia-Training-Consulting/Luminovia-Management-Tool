use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, Row};

pub(super) async fn custom(db: &mut PgConnection, key: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "contact_name",
                "contact_email",
                "contact_phone",
                "contact_description",
            ])
            .from(("private", "dispatch_brief"))
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    let Some(row) = sqlx::query_with(sql, args).fetch_optional(db).await? else {
        return Ok(false);
    };
    for field in [
        "contact_name",
        "contact_email",
        "contact_phone",
        "contact_description",
    ] {
        if !row.try_get::<&str, _>(field)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) async fn read(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                ("r", "version"),
                ("r", "contact_visibility"),
                ("b", "reference_url"),
                ("b", "reference_label"),
                ("b", "reference_description"),
                ("b", "contact_name"),
                ("b", "contact_email"),
                ("b", "contact_phone"),
                ("b", "contact_description"),
            ])
            .from_as(("private", "dispatch_references"), "r")
            .join_as(
                sea_query::JoinType::LeftJoin,
                ("private", "dispatch_brief"),
                "b",
                Expr::col(("b", "job_id")).equals(("r", "job_id")),
            )
            .and_where(Expr::col(("r", "job_id")).eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn lock_request(db: &mut PgConnection, request: &str) -> Result<()> {
    let actor: Expr = Func::cust("auth.uid").into();
    let scope = Func::cust("concat")
        .arg(Expr::val("job-briefing-request:"))
        .arg(actor.cast_as("text"))
        .arg(Expr::val(":"))
        .arg(Expr::val(request.to_owned()));
    let hash = Func::cust("hashtextextended")
        .arg(scope)
        .arg(Expr::val(0_i64));
    let (sql, args) =
        statement(Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(hash)));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn request(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<(String, i32, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .column("expected_version")
            .expr(text("request_payload"))
            .from(("private", "dispatch_write_requests"))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn status(db: &mut PgConnection, key: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("status")
            .from(("private", "dispatch_write_jobs"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn version(db: &mut PgConnection, key: &str) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "dispatch_write_brief"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn write(
    db: &mut PgConnection,
    key: &str,
    exists: bool,
    fields: [&str; 8],
    saved: i32,
) -> Result<()> {
    let stmt = if exists {
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_DISPATCH_WRITE_BRIEF
    } else {
        crate::invoice_repository::business_activity::CREATED_DISPATCH_WRITE_BRIEF
    };
    let mut query = sqlx::query(stmt).bind(key);
    for field in fields {
        query = query.bind(field);
    }
    query = query.bind(saved);
    if exists {
        query = query.bind(crate::invoice_repository::period::write_time());
    }
    query.execute(&mut *db).await?;
    Ok(())
}

pub(super) async fn record_request(
    db: &mut PgConnection,
    request: &str,
    key: &str,
    expected: i32,
    input: &serde_json::Value,
    saved: i32,
) -> Result<()> {
    let mut q = Query::insert();
    q.into_table(("private", "dispatch_write_requests"))
        .columns([
            "actor_id",
            "request_id",
            "job_id",
            "expected_version",
            "request_payload",
            "saved_version",
        ])
        .values([
            Func::cust("auth.uid").into(),
            uuid(request),
            uuid(key),
            Expr::val(expected),
            Expr::val(input.to_string())
                .cast_as("text")
                .cast_as("jsonb"),
            Expr::val(saved),
        ])
        .map_err(|_| super::INVALID)?;
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
