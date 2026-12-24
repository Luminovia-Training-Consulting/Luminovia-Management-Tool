//! Both outboxes use the exact same occurrence timestamps. Keep all
//! per-channel preference checks and device-generation checks in place.
use super::{Assignment, PgConnection, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid_set};
use crate::invoice_repository::{MAX_PAYMENTS, ReadError, consent_effects::Approved};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, OnConflict, Query, UnionType, WithQuery,
};
use std::collections::BTreeSet;

/// A person may simultaneously own the assignment, be a reviewer and
/// perform the correction. The command revalidates each recipient on write.
pub(super) async fn correction(db: &mut PgConnection) -> Result<Vec<String>> {
    let claims = Query::select()
        .expr(text("lecturer_id"))
        .from(("private", "correct_claims"))
        .take();
    let actor = Query::select()
        .expr(Expr::from(Func::cust("auth.uid")).cast_as("text"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "correct_managers"))
            .union(UnionType::All, claims)
            .union(UnionType::All, actor),
    );
    let mut stream = sqlx::query_scalar_with::<_, String, _>(sql, args).fetch(db);
    let mut unique = BTreeSet::new();
    while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
        unique.insert(row?);
        if unique.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
    }
    Ok(unique.into_iter().collect())
}
pub(super) async fn queue(
    db: &mut PgConnection,
    recipients: Approved,
    assignment: Option<Assignment>,
) -> Result<()> {
    if recipients.email.is_empty() && recipients.push.is_empty() {
        return Ok(());
    }
    let state = assignment.map(Assignment::label);
    let rows = Query::select()
        .columns(["id", "created_at", "user_id"])
        .from(("private", "native_notice_rows"))
        .and_where(uuid_set("id", &recipients.email).or(uuid_set("id", &recipients.push)))
        .take();
    let mut batch = CommonTableExpression::new();
    batch.table_name("batch").materialized(true).query(rows);
    let emails = Query::select()
        .columns(["id", "created_at"])
        .expr(Expr::val(state))
        .from("batch")
        .and_where(uuid_set("id", &recipients.email))
        .take();
    let mut mail = Query::insert();
    mail.into_table(("private", "native_notice_email"))
        .columns([
            "notification_id",
            "occurrence_at",
            "assignment_change_state",
        ])
        .select_from_checked(emails)
        .on_conflict(OnConflict::new().do_nothing().to_owned());
    let mut queued = CommonTableExpression::new();
    queued.table_name("mail").query(mail);
    let devices = Query::select()
        .columns([
            ("batch", "id"),
            ("batch", "created_at"),
            ("s", "id"),
            ("s", "consent_generation"),
        ])
        .from("batch")
        .join_as(
            JoinType::InnerJoin,
            ("private", "native_notice_devices"),
            "s",
            Expr::col(("s", "user_id")).equals(("batch", "user_id")),
        )
        .and_where(
            Expr::col(("batch", "id")).eq(sea_query::extension::postgres::PgFunc::any(
                Expr::val(recipients.push)
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
            )),
        )
        .take();
    let mut push = Query::insert();
    push.into_table(("private", "native_notice_push"))
        .columns([
            "notification_id",
            "occurrence_at",
            "subscription_id",
            "subscription_generation",
        ])
        .select_from_checked(devices)
        .on_conflict(OnConflict::new().do_nothing().to_owned());
    let (sql, args) = statement(WithQuery::new().cte(batch).cte(queued).query(push));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
