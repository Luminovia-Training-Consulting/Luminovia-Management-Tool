//! Build the same typed write and event CTEs used by the installer signatures.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::statement;
use sea_query::{
    CommonTableExpression, Expr, Func, Query, SelectStatement, SubQueryStatement, WithQuery,
};

pub(super) fn business(table: &'static str, action: &'static str, key: Expr) -> SelectStatement {
    Query::select()
        .expr(crate::invoice_repository::builder::auth_uid())
        .expr(Expr::Constant(format!("activity.{table}.{action}").into()))
        .expr(key)
        .expr(Expr::Constant(table.into()))
        .from_as("changed", "c")
        .take()
}

pub(super) fn business_write(
    write: impl Into<SubQueryStatement>,
    events: SelectStatement,
    result: Option<SelectStatement>,
) -> WithQuery {
    journal(
        write,
        "command_business_activity",
        &["actor_id", "action", "resource_id", "resource_kind"],
        events,
        result,
    )
}

pub(super) fn state_write(
    write: impl Into<SubQueryStatement>,
    action: &'static str,
    result: Option<SelectStatement>,
) -> WithQuery {
    state_write_for(write, action, Expr::col("course_run_id"), result)
}
pub(super) fn state_write_for(
    write: impl Into<SubQueryStatement>,
    action: &'static str,
    target: Expr,
    result: Option<SelectStatement>,
) -> WithQuery {
    journal(
        write,
        "state_activity_event",
        &["actor_id", "action", "resource_id"],
        Query::select()
            .expr(crate::invoice_repository::builder::auth_uid())
            .expr(Expr::Constant(action.into()))
            .expr(target)
            .from("changed")
            .take(),
        result,
    )
}

fn journal(
    write: impl Into<SubQueryStatement>,
    event_view: &'static str,
    fields: &[&'static str],
    events: SelectStatement,
    result: Option<SelectStatement>,
) -> WithQuery {
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(write);
    let mut event = Query::insert();
    event
        .into_table(("private", event_view))
        .columns(fields.iter().copied())
        .select_from_checked(events);
    let mut query = WithQuery::new();
    query.cte(changed);
    if let Some(mut rows) = result {
        let mut recorded = CommonTableExpression::new();
        recorded.table_name("recorded").query(event);
        query.cte(recorded).query(rows.from("changed").take());
    } else {
        query.query(event);
    }
    query
}

pub(super) fn wire(query: WithQuery) -> String {
    statement(&query).0.0
}

/// Compare a scoped update with its pre-write snapshot.
pub(super) fn revised_by(
    mut write: sea_query::UpdateStatement,
    table: &'static str,
    view: &'static str,
    key: &'static str,
    projection: Expr,
) -> WithQuery {
    use sea_query::{ExprTrait, JoinType};
    write.returning_all();
    let mut events = business(table, "updated", Expr::col(("c", key)));
    // These projections have a non-null primary key. Compare the same
    // pre-update snapshot, excluding operational timestamps.
    let business_fields = |alias: &'static str| {
        Expr::from(Func::cust("to_jsonb").arg(Expr::col(alias)))
            .sub(Expr::Constant("updated_at".into()).cast_as("text"))
            .sub(Expr::Constant("last_seen_at".into()).cast_as("text"))
    };
    events
        .join_as(
            JoinType::InnerJoin,
            ("private", view),
            "previous",
            Expr::col(("c", key)).equals(("previous", key)),
        )
        .and_where(business_fields("c").ne(business_fields("previous")));
    business_write(write, events, Some(Query::select().expr(projection).take()))
}
