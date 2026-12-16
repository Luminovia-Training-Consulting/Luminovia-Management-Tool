//! Schedule mutations. Preserve the installer-reviewed activity signatures
//! for edits of live courses and offers. Evidence uses bound array columns.
use crate::invoice_repository::{
    builder::{statement, uuid},
    business_activity as activity,
};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, Result};

pub(super) async fn shift(
    db: &mut PgConnection,
    key: &str,
    start: String,
    end: String,
    jobs: u64,
) -> Result<bool> {
    for (sql, expected) in [
        (activity::REVIEWED_UPDATED_REPLAN_COURSES, 1),
        (activity::REVIEWED_UPDATED_REPLAN_OFFERS, jobs),
    ] {
        if sqlx::query(sql)
            .bind(&start)
            .bind(&end)
            .bind(key)
            .execute(&mut *db)
            .await?
            .rows_affected()
            != expected
        {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) async fn replace_offers(
    db: &mut PgConnection,
    job: &str,
    starts: Vec<String>,
    ends: Vec<String>,
) -> Result<u64> {
    sqlx::query(activity::DELETED_REPLAN_OFFERS)
        .bind(job)
        .execute(&mut *db)
        .await?;
    Ok(sqlx::query(activity::CREATED_REPLAN_OFFERS)
        .bind(job)
        .bind(starts)
        .bind(ends)
        .execute(db)
        .await?
        .rows_affected())
}
fn unpack(values: Vec<String>, cast: &'static str) -> Expr {
    Expr::from(Func::cust("unnest").arg(Expr::val(values).cast_as("text[]"))).cast_as(cast)
}
pub(super) async fn retire(
    db: &mut PgConnection,
    ids: &[&str],
    group: &str,
    courses: Vec<String>,
    offers: Vec<String>,
) -> Result<u64> {
    let mut source = Query::select();
    source
        .expr(unpack(ids.iter().map(|s| s.to_string()).collect(), "uuid"))
        .expr(uuid(group))
        .expr(unpack(courses, "jsonb"))
        .expr(unpack(offers, "jsonb"));
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "replan_retired"))
            .columns([
                "course_session_id",
                "group_id",
                "course_session",
                "offer_sessions",
            ])
            .select_from(source)
            .expect("four course retirement columns"),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) async fn delete_sessions(
    db: &mut PgConnection,
    ids: &[&str],
    jobs: usize,
) -> Result<bool> {
    for (sql, n) in [
        (activity::DELETED_REPLAN_OFFERS_2, jobs),
        (activity::DELETED_REPLAN_COURSES, 1),
    ] {
        if sqlx::query(sql)
            .bind(ids)
            .execute(&mut *db)
            .await?
            .rows_affected()
            != (n * ids.len()) as u64
        {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) async fn append(
    db: &mut PgConnection,
    run: &str,
    start: String,
    end: String,
) -> Result<u64> {
    let id: String = sqlx::query_scalar(activity::CREATED_REPLAN_COURSES)
        .bind(run)
        .bind(&start)
        .bind(&end)
        .fetch_one(&mut *db)
        .await?;
    Ok(sqlx::query(activity::CREATED_REPLAN_OFFERS_2)
        .bind(id)
        .bind(start)
        .bind(end)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) async fn supersede(
    db: &mut PgConnection,
    amendment: &str,
    ids: Vec<String>,
) -> Result<u64> {
    let mut source = Query::select();
    source.expr(unpack(ids, "uuid")).expr(uuid(amendment));
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "replan_outdated"))
            .columns(["session_id", "amendment_id"])
            .select_from(source)
            .expect("two supersession columns"),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
