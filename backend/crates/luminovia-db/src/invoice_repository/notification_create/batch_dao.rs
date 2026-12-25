//! Both outboxes use the exact same occurrence timestamps. Keep all
//! per-channel preference checks and device-generation checks in place.
use super::{Assignment, PgConnection, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid_set};
use crate::invoice_repository::{MAX_PAYMENTS, ReadError, consent_effects::Approved};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, OnConflict, Query, UnionType, WithQuery,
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
        .expr(crate::invoice_repository::builder::auth_uid().cast_as("text"))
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
    let recipient_filter = uuid_set("id", &recipients.email).or(uuid_set("id", &recipients.push));
    let rows = Query::select()
        .columns(["id", "created_at", "user_id"])
        .from(("private", "native_notice_rows"))
        .and_where(recipient_filter)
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
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning(Query::returning().expr(Expr::val(1)));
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
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning(Query::returning().expr(Expr::val(1)));
    let mut push_cte = CommonTableExpression::new();
    push_cte.table_name("push").query(push);
    let summary = Query::select()
        .expr_as(
            Expr::exists(Query::select().expr(Expr::val(1)).from("mail").take()),
            "mail_queued",
        )
        .expr_as(
            Expr::exists(Query::select().expr(Expr::val(1)).from("push").take()),
            "push_queued",
        )
        .take();
    let (sql, args) = statement(
        WithQuery::new()
            .cte(batch)
            .cte(queued)
            .cte(push_cte)
            .query(summary),
    );
    let (mail_queued, push_queued): (bool, bool) =
        sqlx::query_as_with(sql, args).fetch_one(&mut *db).await?;
    if mail_queued {
        crate::storage::emit_pg_notify(&mut *db, "luminovia_mail_queue", "notice").await?;
    }
    if push_queued {
        crate::storage::emit_pg_notify(&mut *db, "luminovia_push_queue", "notice").await?;
    }
    Ok(())
}

pub(super) async fn notify_portal_events(
    db: &mut PgConnection,
    notification_ids: &[String],
) -> Result<()> {
    if notification_ids.is_empty() {
        return Ok(());
    }
    const MAX_PORTAL_EVENT_RECIPIENTS: u64 = 64;
    let (sql, args) = statement(
        Query::select()
            .distinct()
            .expr_as(text("user_id"), "uid")
            .from(("private", "native_notice_rows"))
            .and_where(uuid_set("id", notification_ids))
            .order_by("uid", sea_query::Order::Asc)
            .limit(MAX_PORTAL_EVENT_RECIPIENTS),
    );
    let user_ids: Vec<String> = sqlx::query_scalar_with(sql, args)
        .fetch_all(&mut *db)
        .await?;
    let mut emitted = BTreeSet::new();
    for raw in user_ids {
        if let Ok(uid) = luminovia_domain::identifiers::uuid_lower(&raw)
            && emitted.insert(uid.clone())
        {
            let payload = serde_json::json!({"kind":"notification","user_id":uid}).to_string();
            crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &payload).await?;
        }
    }
    Ok(())
}
