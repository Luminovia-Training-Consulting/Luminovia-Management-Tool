//! Shared-schedule reads, gates and consent events. The two activity writes
//! must retain the exact statement signatures installed by the reader.
use crate::invoice_repository::{
    builder::{statement, text, uuid},
    business_activity as activity,
};
use sea_query::{Expr, ExprTrait, Func, LockType, Order, Query};
use sqlx::{PgConnection, Result, postgres::PgRow};

pub(super) async fn roots(db: &mut PgConnection, run: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("group_id"), "group_id")
            .column("run_id")
            .from(("private", "change_details"))
            .and_where(Expr::col("run_id").eq(run.to_owned()))
            .and_where(Expr::col("group_id").equals("id"))
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn reserve(db: &mut PgConnection, key: &str, hash: String) -> Result<bool> {
    Ok(sqlx::query(activity::REVIEWED_UPDATED_CONSENT_REQUESTS)
        .bind(key)
        .bind(hash)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub(super) async fn siblings(db: &mut PgConnection, claim: &str) -> Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "replan_claims"))
            .and_where(Expr::col("id").ne(uuid(claim)))
            .order_by(("replan_claims", "id"), Order::Asc)
            .limit(21),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) struct Sibling<'a> {
    pub claim: &'a str,
    pub teacher: &'a str,
    pub reason: &'a str,
    pub original: &'a str,
    pub proposed: String,
    pub fingerprint: String,
    pub group: &'a str,
}
pub(super) async fn insert(db: &mut PgConnection, s: Sibling<'_>) -> Result<String> {
    sqlx::query_scalar(activity::CREATED_REPLAN_SIBLINGS)
        .bind(s.claim)
        .bind(s.teacher)
        .bind(s.reason)
        .bind(s.original)
        .bind(s.proposed)
        .bind(s.fingerprint)
        .bind(s.group)
        .fetch_one(db)
        .await
}
pub(super) async fn submitted(db: &mut PgConnection, key: &str, snapshot: String) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "consent_events"))
            .columns([
                "change_id",
                "actor_id",
                "action",
                "previous_version",
                "snapshot",
            ])
            .values_panic([
                uuid(key).into(),
                Expr::from(Func::cust("auth.uid")).into(),
                Expr::Constant("submit".into()).into(),
                Expr::val(0i32).into(),
                Expr::val(snapshot).cast_as("text").cast_as("jsonb").into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn unfilled(db: &mut PgConnection) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "replan_jobs"))
            .and_where(Expr::col("status").ne(Expr::Constant("filled".into())))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn lock_lms(db: &mut PgConnection) -> Result<bool> {
    for (table, column) in [
        ("catalogue_lms_platform", "enabled"),
        ("replan_company", "id"),
        ("replan_premium", "organisation_id"),
    ] {
        let (sql, args) = statement(
            Query::select()
                .column(column)
                .from(("private", table))
                .lock(LockType::Share),
        );
        if sqlx::query_with(sql, args)
            .fetch_optional(&mut *db)
            .await?
            .is_none()
        {
            return Ok(false);
        }
    }
    Ok(true)
}
