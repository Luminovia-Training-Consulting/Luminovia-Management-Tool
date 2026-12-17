//! Actor and proposer facts for a replacement offer.
use crate::commands::path;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin},
    Query, SelectStatement,
    extension::postgres::PgFunc,
};

pub(super) fn swap_parties() -> SelectStatement {
    let proposer_can_manage = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "p")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).equals(("p", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "rp",
                Expr::col(("rp", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("p", "id")).equals(("o", "requested_by")))
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::col(("rp", "permission")).eq("jobs.manage"))
            .take(),
    );
    let invitation_route = Expr::col(("o", "mode"))
        .eq("open")
        .or(Expr::col(("a", "id")).eq(PgFunc::any(Expr::col(("o", "invited_user_ids")))));
    Query::select()
        .columns([
            ("o", "id"),
            ("c", "job_id"),
            ("o", "original_claim_id"),
            ("o", "requested_by"),
            ("c", "lecturer_id"),
        ])
        .expr_as(
            Expr::col(("a", "manager")).or(Expr::col(("a", "teacher"))
                .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))),
            "can_manage",
        )
        .expr_as(proposer_can_manage, "proposer_can_manage")
        .from_as(("private", "replacement_offers"), "o")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("o", "original_claim_id")),
        )
        .join_as(CrossJoin, ("private", "market_actor"), "a", Expr::val(true))
        .and_where(
            Expr::col(("a", "manager"))
                .or(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                .or(Expr::col(("a", "teacher"))
                    .and(invitation_route)
                    .and(path().eq("/rpc/claim_replacement"))),
        )
        .take()
}

#[test]
fn swap_parties_keep_claim_and_invitation_path_boundaries() {
    use sea_query::PostgresQueryBuilder;
    let sql = swap_parties().to_string(PostgresQueryBuilder);
    assert!(sql.contains(r#""a"."id" = ANY("o"."invited_user_ids")"#));
    assert!(sql.contains("/rpc/claim_replacement"));
    assert!(sql.contains("jobs.manage"));
    assert!(sql.contains("proposer_can_manage"));
    assert!(sql.contains("active"));
    assert!(sql.contains("replacement_offers"));
    assert!(sql.contains("lecturer_id"));
}
