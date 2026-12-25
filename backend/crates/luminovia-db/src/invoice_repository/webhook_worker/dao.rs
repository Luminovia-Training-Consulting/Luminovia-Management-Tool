//! Polling reads only delivery metadata. The scoped signing query alone
//! joins the subscription secret and only returns the key used by the relay.
use super::{PgConnection, PgRow, Reference, Result};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockBehavior, LockType, Order, Query, SelectStatement,
};
use sqlx::{Row, ValueRef};
fn facts() -> SelectStatement {
    let mut q = Query::select();
    q.columns([
        "destination",
        "integration_version",
        "key_version",
        "purpose",
        "subscription_revoked",
        "key_revoked",
        "organisation_archived",
        "issuer_active",
        "issuer_staff",
        "academy_admin",
        "email_confirmed_at",
        "accounting_issuer",
        "accounting_read",
        "accounting_staff",
        "linked_invoice",
        "linked_run",
        "run_archived",
        "published",
        "edition",
        "platform_lms",
        "premium_enabled",
        "activation",
        "version",
        "webhook_access_epoch",
        "premium_version",
        "release_commit",
        "licensed_release",
        "academy_release_commit",
        "event_type",
        "attempts",
    ]);
    for (column, label) in [
        ("organisation_id", "company"),
        ("expires_at", "expiry"),
        ("modules", "parts"),
        ("starts_at", "start"),
        ("licence_end", "end_at"),
        ("event_id", "event_id"),
        ("invoice_id", "invoice"),
        ("course_id", "course"),
        ("occurred_at", "occurrence"),
        ("id", "delivery"),
        ("available_at", "ready"),
    ] {
        q.expr_as(text(column), label);
    }
    q.from(("private", "webhook_facts"));
    q
}
fn time(at: &str) -> Expr {
    Expr::val(at.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}

pub(super) fn present(row: &PgRow, column: &str) -> Result<bool> {
    Ok(!row.try_get_raw(column)?.is_null())
}
fn page_query(
    ready: &str,
    earliest: &str,
    companies: &[String],
    aliases: &[String],
    cursor: Option<&(String, String)>,
) -> SelectStatement {
    // Paired arrays must stay zipped. An independent IN list for each column
    // would allow a destination belonging to a different tenant.
    let mut pairs = Query::select();
    pairs
        .expr(
            Func::cust("unnest").arg(
                Expr::val(companies.to_vec())
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
            ),
        )
        .expr(Func::cust("unnest").arg(Expr::val(aliases.to_vec()).cast_as("text[]")));
    let mut q = facts();
    q.and_where(Expr::col("available_at").lte(time(ready)))
        .and_where(Expr::col("occurred_at").gte(time(earliest)))
        .and_where(Expr::col("attempts").lt(5))
        .and_where(
            Expr::tuple([Expr::col("organisation_id"), Expr::col("destination")])
                .in_subquery(pairs),
        )
        .order_by("available_at", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(64);
    if let Some((at, id)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col("available_at"), Expr::col("id")])
                .gt(Expr::tuple([time(at), uuid(id)])),
        );
    }
    q
}
pub(super) async fn page(
    db: &mut PgConnection,
    ready: &str,
    earliest: &str,
    companies: &[String],
    aliases: &[String],
    cursor: Option<&(String, String)>,
) -> Result<Vec<PgRow>> {
    let (s, a) = statement(&page_query(ready, earliest, companies, aliases, cursor));
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn signing_record(db: &mut PgConnection, p: &Reference) -> Result<Option<PgRow>> {
    local_context!(&mut *db,"webhook_id"=>&p.p_id,"webhook_lease"=>&p.p_token,).await?;
    let (s, a) = statement(
        Query::select()
            .column(("f", sea_query::Asterisk))
            .column(("k", "signing_secret"))
            .from_subquery(facts(), "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "webhook_secret"),
                "k",
                Expr::col(("k", "id")).eq(Expr::col(("f", "delivery")).cast_as("uuid")),
            ),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn expire(db: &mut PgConnection, expiry: &str) -> Result<()> {
    let mut stale = Query::select();
    stale
        .column("id")
        .from(("private", "webhook_queue"))
        .and_where(Expr::col("occurred_at").lt(time(expiry)))
        .order_by("occurred_at", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(200)
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    let (s, a) = statement(
        Query::delete()
            .from_table(("private", "webhook_stale"))
            .and_where(Expr::col("id").in_subquery(stale)),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
fn reap_exhausted_query(ready: &str, now: &str) -> sea_query::WithQuery {
    use sea_query::{CommonTableExpression, Keyword, OnConflict, WithQuery};
    let mut stale = Query::select();
    stale
        .column("id")
        .from(("private", "webhook_queue"))
        .and_where(Expr::col("state").eq(Expr::Constant("pending".into())))
        .and_where(Expr::col("attempts").gte(5))
        .and_where(Expr::col("available_at").lte(time(ready)))
        .order_by("available_at", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(200)
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    let write = Query::update()
        .table(("private", "webhook_queue"))
        .value("state", Expr::Constant("failed".into()))
        .value("lease_token", Expr::Keyword(Keyword::Null))
        .and_where(Expr::col("id").in_subquery(stale))
        .returning_col("id")
        .take();
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(write);
    let insert = Query::insert()
        .into_table(("private", "webhook_delivery_events"))
        .columns(["id", "action", "resource_id", "created_at"])
        .select_from_checked(
            Query::select()
                .expr(Func::cust("gen_random_uuid"))
                .expr(Expr::Constant("webhook.delivery_failed".into()))
                .column("id")
                .expr(time(now))
                .from("changed")
                .take(),
        )
        .on_conflict(OnConflict::column("id").do_nothing().to_owned())
        .take();
    let mut recorded = CommonTableExpression::new();
    recorded.table_name("recorded").query(insert);
    let mut q = WithQuery::new();
    q.cte(changed).cte(recorded).query(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from("changed")
            .take(),
    );
    q
}
pub(super) async fn reap_exhausted(db: &mut PgConnection, ready: &str, now: &str) -> Result<()> {
    let (sql, args) = statement(&reap_exhausted_query(ready, now));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn claim(
    db: &mut PgConnection,
    id: &str,
    token: &str,
    attempts: i32,
    next: i32,
    until: String,
    ready: &str,
) -> Result<bool> {
    let mut lock = Query::select();
    lock.column("id")
        .from(("private", "webhook_queue"))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("attempts").eq(attempts))
        .and_where(Expr::col("state").eq(Expr::Constant("pending".into())))
        .and_where(Expr::col("available_at").lte(time(ready)))
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    let (s, a) = statement(
        Query::update()
            .table(("private", "webhook_queue"))
            .value("lease_token", uuid(token))
            .value("attempts", next)
            .value("available_at", time(&until))
            .and_where(Expr::col("id").in_subquery(lock)),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn attempts(
    db: &mut PgConnection,
    id: &str,
    token: &str,
    observed: &str,
) -> Result<Option<i32>> {
    let (s, a) = statement(
        Query::select()
            .column("attempts")
            .from(("private", "webhook_queue"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("lease_token").eq(uuid(token)))
            .and_where(Expr::col("state").eq(Expr::Constant("pending".into())))
            .and_where(Expr::col("available_at").gt(time(observed)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_optional(db).await?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn poll_never_reads_or_binds_a_signing_secret() {
        let query = page_query(
            "at",
            "since",
            &["first".into(), "second".into()],
            &["route1".into(), "route2".into()],
            Some(&("cursor".into(), "last".into())),
        );
        let (s, _) = statement(&query);
        assert!(!s.0.contains("secret"));
        assert!(!s.0.contains("route1"));
        assert!(!s.0.contains("cursor"));
        assert_eq!(s.0.matches("unnest").count(), 2);
    }
    #[test]
    fn reap_exhausted_marks_expired_fifth_attempt_rows_failed() {
        let (s, _) = statement(&reap_exhausted_query("ready", "now"));
        assert!(s.0.contains("SKIP LOCKED"));
        assert!(s.0.contains("webhook_delivery_events"));
        assert!(s.0.contains("gen_random_uuid"));
        assert!(s.0.contains("attempts"));
        assert!(s.0.contains("available_at"));
        assert!(s.0.contains("lease_token"));
        assert!(!s.0.contains("secret"));
    }
}
fn finish_query(
    id: &str,
    token: &str,
    state: &str,
    available: &str,
    event: Option<String>,
    action: Option<String>,
    now: &str,
) -> sea_query::WithQuery {
    use sea_query::{CommonTableExpression, Keyword, OnConflict, WithQuery};
    let write = Query::update()
        .table(("private", "webhook_queue"))
        .value("state", state)
        .value("lease_token", Expr::Keyword(Keyword::Null))
        .value("available_at", time(available))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("lease_token").eq(uuid(token)))
        .and_where(Expr::col("state").eq("pending"))
        .and_where(Expr::col("available_at").gt(Func::cust("statement_timestamp")))
        .returning_col("id")
        .take();
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(write);
    let event = Expr::val(event).cast_as("text");
    let mut insert = Query::insert();
    insert
        .into_table(("private", "webhook_delivery_events"))
        .columns(["id", "action", "resource_id", "created_at"])
        .select_from_checked(
            Query::select()
                .expr(event.clone().cast_as("uuid"))
                .expr(Expr::val(action).cast_as("text"))
                .column("id")
                .expr(time(now))
                .from("changed")
                .and_where(event.is_not_null())
                .take(),
        )
        .on_conflict(OnConflict::column("id").do_nothing().to_owned());
    let mut recorded = CommonTableExpression::new();
    recorded.table_name("recorded").query(insert);
    let mut q = WithQuery::new();
    q.cte(changed).cte(recorded).query(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from("changed")
            .take(),
    );
    q
}
pub fn webhook_finish_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| statement(&finish_query("", "", "", "", None, None, "")).0.0);
    &SQL
}
pub(super) async fn finish(
    db: &mut PgConnection,
    id: &str,
    token: &str,
    state: &str,
    available: &str,
    action: Option<String>,
    now: &str,
) -> Result<()> {
    let event = action
        .as_ref()
        .map(|_| crate::invoice_repository::request_keys::fresh())
        .transpose()?;
    let (sql, args) = statement(&finish_query(
        id, token, state, available, event, action, now,
    ));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
#[test]
fn retry_and_delivery_share_a_signed_lease_check() {
    let (sql, _) = statement(&finish_query(
        "delivery",
        "lease",
        "failed",
        "later",
        Some("activity".into()),
        Some("webhook.delivery_failed".into()),
        "now",
    ));
    assert_eq!(sql.0, webhook_finish_signature());
    assert!(sql.0.contains("statement_timestamp") && sql.0.contains("IS NOT NULL"));
    assert!(!sql.0.contains("webhook.delivery_failed"));
}
