//! Persistence operations for leaving a waitlist.
use super::super::{DENIED, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query};
use sqlx::PgConnection;

pub(super) async fn leave(db: &mut PgConnection, job_id: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "waiting_actor"))
            .lock_shared(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    for (table, column) in [
        ("waiting_interests", "job_id"),
        ("waiting_notices", "resource_id"),
    ] {
        let (sql, args) = statement(
            Query::delete()
                .from_table(("private", table))
                .and_where(Expr::col(column).eq(uuid(job_id)))
                .and_where(Expr::col("user_id").eq(Func::cust("auth.uid"))),
        );
        sqlx::query_with(sql, args).execute(&mut *db).await?;
    }
    Ok(())
}

pub(super) async fn load_rows(
    db: &mut PgConnection,
    key: Option<&str>,
) -> Result<Vec<sqlx::postgres::PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("job_id"), "job_id")
        .expr_as(text("joined_at"), "joined_at")
        .columns([
            "title",
            "status",
            "visible",
            "teaching_language",
            "languages",
            "required",
            "qualifications",
            "evidence",
            "exempt",
        ])
        .from(("private", "waiting_own"));
    if let Some(key) = key {
        q.and_where(Expr::col("job_id").eq(uuid(key)));
    }
    let (sql, args) = statement(
        q.order_by("joined_at", Order::Desc)
            .order_by("job_id", Order::Asc)
            .limit(100),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

enum Detail {
    Subjects,
    Times,
}
async fn details(
    db: &mut PgConnection,
    ids: &[&str],
    detail: Detail,
) -> Result<Vec<(String, String)>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let (table, field) = match detail {
        Detail::Subjects => ("waiting_subjects", "topic_id"),
        Detail::Times => ("waiting_times", "ends_at"),
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .expr(text(field))
            .from(("private", table))
            .and_where(Expr::col("job_id").is_in(ids.iter().map(|id| uuid(id))))
            .limit(50001),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn subjects(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<(String, String)>> {
    details(db, ids, Detail::Subjects).await
}
pub(super) async fn times(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<(String, String)>> {
    details(db, ids, Detail::Times).await
}

pub(super) async fn substitution_rows(
    db: &mut PgConnection,
    job: Option<&str>,
) -> Result<Vec<sqlx::postgres::PgRow>> {
    let mut q = Query::select();
    for column in [
        "id",
        "job_id",
        "original_claim_id",
        "target_user_id",
        "expires_at",
        "created_at",
        "accepted_claim_id",
    ] {
        q.expr_as(Expr::col(("h", column)).cast_as("text"), column);
    }
    for column in [
        "target_name",
        "proposer_name",
        "recipient",
        "proposer",
        "original",
        "manager",
        "priced",
        "reason",
        "status",
        "released",
    ] {
        q.column(("h", column));
    }
    q.expr_as(Expr::col(("q", "quote")).cast_as("text"), "quote")
        .column(("q", "quote_hash"))
        .expr_as(Expr::col(("t", "terms")).cast_as("text"), "terms")
        .from_as(("private", "handoff_history"), "h")
        .join_as(
            JoinType::LeftJoin,
            ("private", "handoff_quotes"),
            "q",
            Expr::col(("h", "id")).equals(("q", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "handoff_terms"),
            "t",
            Expr::col(("h", "id")).equals(("t", "id")),
        );
    q.and_where(match job {
        Some(key) => Expr::col(("h", "job_id")).eq(uuid(key)),
        None => Expr::col(("h", "recipient")),
    });
    let (sql, args) = statement(
        q.order_by(("h", "created_at"), Order::Desc)
            .order_by(("h", "id"), Order::Asc)
            .limit(100),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn job_access(db: &mut PgConnection, job: &str) -> Result<(bool, bool)> {
    let owned = Query::select()
        .column("job_id")
        .from(("private", "release_claims_v2"))
        .and_where(Expr::col("job_id").eq(uuid(job)))
        .and_where(Expr::col("own"))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .column("manager")
            .expr(Expr::exists(owned))
            .from(("private", "market_actor")),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
