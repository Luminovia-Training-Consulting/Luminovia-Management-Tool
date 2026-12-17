use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn case_requests() -> SelectStatement {
    let active_item = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "invoice_items"), "i")
        .and_where(Expr::col(("i", "claim_id")).equals(("b", "claim_id")))
        .and_where(Expr::col(("i", "active")))
        .take();
    let outstanding = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "invoice_exception_approvals"), "b")
        .and_where(Expr::col(("b", "request_id")).equals(("r", "id")))
        .and_where(Expr::col(("b", "revoked_at")).is_null())
        .and_where(Expr::exists(active_item).not())
        .take();
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "claim_id"),
            ("r", "reason"),
            ("r", "status"),
            ("r", "requested_at"),
            ("r", "resolution_note"),
        ])
        .expr_as(Expr::col(("r", "requested_by")).eq(uid()), "mine")
        .expr_as(Expr::exists(outstanding), "outstanding")
        .from_as(("private", "invoice_review_requests"), "r")
        .join_as(
            JoinType::CrossJoin,
            ("private", "case_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "finance")).or(
            Expr::col(("a", "lecturer")).and(Expr::col(("r", "requested_by")).equals(("a", "id"))),
        ))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn case_requests_keep_caller_scope_and_outstanding_exception_gate() {
        let sql = case_requests().to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#""r"."requested_by" = auth.uid() AS "mine""#));
        for marker in [
            r#""a"."finance""#,
            r#""a"."lecturer""#,
            r#""r"."requested_by" = "a"."id""#,
            r#""b"."request_id" = "r"."id""#,
            r#""b"."revoked_at" IS NULL"#,
            r#""i"."claim_id" = "b"."claim_id""#,
            r#""i"."active""#,
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
    }
}
