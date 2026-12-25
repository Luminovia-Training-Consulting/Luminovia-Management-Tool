use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, InsertStatement, JoinType, OnConflict, Order, Query};
use sqlx::PgConnection;

pub(super) async fn recipients(
    db: &mut PgConnection,
    event: &'static str,
) -> sqlx::Result<Vec<String>> {
    let (sql, args) = statement(
        Query::select()
            .distinct()
            .expr(text("course_id"))
            .from(("private", "schedule_hook_recipients"))
            .and_where(Expr::col("event_type").eq(event))
            .limit(50001),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn cancel(db: &mut PgConnection) -> sqlx::Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "schedule_hook_cancellations"))
            .value("state", Expr::Constant("cancelled".into()))
            .value("lease_token", Expr::Keyword(sea_query::Keyword::Null))
            .and_where(Expr::col("state").eq(Expr::Constant("pending".into()))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

// One zipped row per event. Keep the left join so a missing event fails closed.
fn queue(ids: Vec<String>, runs: Vec<String>, kinds: Vec<&'static str>) -> InsertStatement {
    let expand =
        |v: Vec<String>| Func::cust("unnest").arg(Expr::val(v).cast_as("text[]").cast_as("uuid[]"));
    let events = Query::select()
        .expr_as(expand(ids), "id")
        .expr_as(expand(runs), "course_id")
        .expr_as(
            Func::cust("unnest").arg(
                Expr::val(kinds.into_iter().map(str::to_owned).collect::<Vec<_>>())
                    .cast_as("text[]"),
            ),
            "event_type",
        )
        .take();
    let matching = |key: &'static str| Expr::col(("e", key)).eq(Expr::col(("s", key)));
    let eligible = Query::select()
        .columns([
            ("e", "id"),
            ("s", "subscription_id"),
            ("s", "course_id"),
            ("s", "event_type"),
            ("s", "academy_release"),
        ])
        .from_as(("private", "schedule_hook_recipients"), "s")
        .join_subquery(
            JoinType::LeftJoin,
            events,
            "e",
            matching("course_id").and(matching("event_type")),
        )
        .order_by(("s", "course_id"), Order::Asc)
        .order_by(("s", "event_type"), Order::Asc)
        .order_by(("s", "subscription_id"), Order::Asc)
        .take();
    Query::insert()
        .into_table(("private", "schedule_hook_queue"))
        .columns([
            "event_id",
            "subscription_id",
            "course_id",
            "event_type",
            "academy_release_commit",
        ])
        .select_from_checked(eligible)
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take()
}
pub(super) async fn enqueue(
    db: &mut PgConnection,
    ids: Vec<String>,
    runs: Vec<String>,
    kinds: Vec<&'static str>,
) -> sqlx::Result<()> {
    let (sql, args) = statement(&queue(ids, runs, kinds));
    let result = sqlx::query_with(sql, args).execute(&mut *db).await?;
    if result.rows_affected() > 0 {
        crate::storage::emit_pg_notify(&mut *db, "luminovia_webhook_queue", "schedule").await?;
    }
    Ok(())
}
#[test]
fn one_bound_batch_rechecks_recipient_permissions() {
    let (s, _) = statement(&queue(
        vec!["event".into()],
        vec!["run".into()],
        vec!["test-notice"],
    ));
    let sql = s.0.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(sql.contains("LEFT JOIN") && sql.contains("ON CONFLICT DO NOTHING"));
    assert_eq!(s.0.matches("unnest").count(), 3);
    assert!(!s.0.contains("test-notice"));
}
