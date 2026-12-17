use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "label"),
            ("t", "scopes"),
            ("t", "created_at"),
            ("t", "expires_at"),
            ("t", "last_used_at"),
            ("t", "revoked_at"),
        ])
        .from_as(("private", "account_api_tokens"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "api_account"),
            "a",
            Expr::col(("a", "id")).equals(("t", "user_id")),
        )
        .take()
}
