//! Skip locked rows to give concurrent workers disjoint scan batches.
use super::{INVALID, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{
    Expr, ExprTrait, JoinType, LockBehavior, LockType, NullOrdering, Order, Query, SelectStatement,
};

const SCAN: &str = "last_reminder_scan_at";

fn instant(at: &str) -> Expr {
    Expr::val(at.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}

fn due(scan: Expr, stale: &str) -> Expr {
    scan.clone().is_null().or(scan.lte(instant(stale)))
}

fn batch(push: bool, limit: u64, stale: &str) -> SelectStatement {
    let mut q = Query::select();
    if push {
        let mut oldest = Query::select();
        oldest
            .column(("d", SCAN))
            .from_as(("private", "relay_reminder_devices"), "d")
            .and_where(Expr::col(("d", "user_id")).equals(("p", "user_id")))
            .and_where(due(Expr::col(("d", SCAN)), stale))
            .order_by_with_nulls(("d", SCAN), Order::Asc, NullOrdering::First)
            .order_by(("d", "id"), Order::Asc)
            .limit(1);
        q.expr(Expr::col(("p", "user_id")).cast_as("text"))
            .from_as(("private", "relay_reminder_push"), "p")
            .join_lateral(
                JoinType::InnerJoin,
                oldest,
                "oldest",
                Expr::Constant(true.into()),
            )
            .order_by_with_nulls(("oldest", SCAN), Order::Asc, NullOrdering::First)
            .order_by(("p", "user_id"), Order::Asc)
            .lock_with_tables_behavior(LockType::Update, ["p"], LockBehavior::SkipLocked);
    } else {
        q.expr(text("user_id"))
            .from(("private", "relay_reminder_email"))
            .and_where(due(Expr::col(SCAN), stale))
            .order_by_with_nulls(SCAN, Order::Asc, NullOrdering::First)
            .order_by("user_id", Order::Asc)
            .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    }
    q.limit(limit);
    q
}

pub(super) async fn users(
    db: &mut PgConnection,
    push: bool,
    limit: i32,
    stale: &str,
) -> Result<Vec<String>> {
    let (sql, args) = statement(&batch(
        push,
        u64::try_from(limit).map_err(|_| INVALID)?,
        stale,
    ));
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn claim_devices(
    db: &mut PgConnection,
    users: &[String],
    stale: &str,
    at: &str,
) -> Result<Vec<String>> {
    let mut locked = Query::select();
    locked
        .column("id")
        .from(("private", "relay_reminder_devices"))
        .and_where(uuid_set("user_id", users))
        .and_where(due(Expr::col(SCAN), stale))
        .order_by("user_id", Order::Asc)
        .order_by("id", Order::Asc)
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    let (sql, args) = statement(
        Query::update()
            .table(("private", "relay_reminder_devices"))
            .value(SCAN, instant(at))
            .and_where(Expr::col("id").in_subquery(locked))
            .returning(Query::returning().expr(text("user_id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn push_locks_only_the_outer_recipient_and_both_channels_bind_cutoff() {
        for push in [true, false] {
            let (sql, _) = statement(&batch(push, 25, "bound-cutoff"));
            assert!(!sql.0.contains("bound-cutoff"));
            assert!(sql.0.contains("NULLS FIRST"));
            assert!(sql.0.contains("SKIP LOCKED"));
            assert_eq!(sql.0.contains("LATERAL"), push);
            assert_eq!(sql.0.contains("FOR UPDATE OF \"p\""), push);
        }
    }
}
