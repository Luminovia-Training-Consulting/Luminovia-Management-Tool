use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn notice_invites() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("e", "ends_at")])
        .from_as(("private", "invite_events"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "invite_roster"),
            "r",
            Expr::col(("r", "event_id")).equals(("e", "id")),
        )
        .and_where(Expr::col(("r", "recipient_id")).eq(uid()))
        .and_where(Expr::col(("r", "withdrawn")).not())
        .take()
}

#[test]
fn invite_notice_is_bound_to_the_recipient_and_not_withdrawn() {
    let sql = notice_invites().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#""r"."event_id" = "e"."id""#));
    assert!(sql.contains(r#""r"."recipient_id" = auth.uid()"#));
    assert!(sql.contains(r#"NOT "r"."withdrawn""#));
}
