use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement, UnionType};

fn delivery(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .columns([
            (alias, "id"),
            (alias, "notification_id"),
            (alias, "occurrence_at"),
        ])
        .from_as(("private", "relay_scope"), "s")
        .join_as(
            InnerJoin,
            ("private", table),
            alias,
            Expr::col((alias, "id"))
                .equals(("s", "target"))
                .and(Expr::col((alias, "lease_token")).equals(("s", "token"))),
        )
        .and_where(Expr::col((alias, "lease_until")).gt(Func::cust("now")))
        .take()
}
pub(super) fn statement() -> SelectStatement {
    let operation = Expr::col(("s", "operation"));
    let mut email = delivery("notification_email_outbox", "e");
    email
        .columns([
            ("e", "academy_release_commit"),
            ("e", "assignment_change_state"),
        ])
        .expr_as(
            Expr::val(Option::<String>::None).cast_as("uuid"),
            "subscription_id",
        )
        .and_where(
            operation
                .clone()
                .eq("prepare_email")
                .and(Expr::col(("e", "state")).eq("leased"))
                .or(operation
                    .clone()
                    .eq("authorize_email")
                    .and(Expr::col(("s", "internal")).not())
                    .and(Expr::col(("e", "state")).eq("sending"))
                    .and(Expr::col(("e", "academy_authorized_at")).is_null())),
        );
    let push = delivery("notification_push_outbox", "p")
        .expr(Expr::val(Option::<String>::None))
        .expr(Expr::val(Option::<String>::None))
        .column(("p", "subscription_id"))
        .and_where(Expr::col(("s", "internal")))
        .and_where(operation.eq("prepare_push"))
        .and_where(Expr::col(("p", "state")).eq("leased"))
        .take();
    email.union(UnionType::All, push).take()
}
