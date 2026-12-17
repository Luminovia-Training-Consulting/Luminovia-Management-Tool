use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn spend_claims() -> SelectStatement {
    Query::select()
        .columns([
            ("l", "organisation_id"),
            ("l", "job_id"),
            ("l", "currency"),
            ("l", "gross_total_amount"),
        ])
        .expr_as(Expr::col(("p", "id")), "teacher")
        .column(("p", "display_name"))
        .from_as(("private", "claim_revenue_ledger"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("private", "spend_companies"),
            "a",
            Expr::col(("a", "id")).equals(("l", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .equals(("l", "claim_id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("l", "lecturer_id")),
        )
        .take()
}
pub(super) fn spend_teachers() -> SelectStatement {
    let request = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "spend_requests"), "r")
        .and_where(Expr::col(("r", "job_id")).equals(("c", "job_id")))
        .take();
    Query::select()
        .columns([("c", "job_id"), ("c", "id"), ("c", "created_at")])
        .expr_as(Expr::col(("p", "id")), "teacher")
        .column(("p", "display_name"))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::exists(request))
        .take()
}
pub(super) fn spend_members() -> SelectStatement {
    Query::select()
        .columns([("o", "id"), ("o", "name"), ("o", "time_zone")])
        .from_as(("public", "organisations"), "o")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("o", "id")),
        )
        .take()
}
pub(super) fn spend_ledger() -> SelectStatement {
    Query::select()
        .columns([
            ("l", "organisation_id"),
            ("l", "accepted_at"),
            ("l", "currency"),
            ("l", "gross_total_amount"),
        ])
        .from_as(("private", "claim_revenue_ledger"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("l", "organisation_id")),
        )
        .take()
}
