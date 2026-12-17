//! Direct client and lecturer history relationships from claims and organisations.
use crate::commands::uid;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn reader_chat_history(_: super::Source) -> SelectStatement {
    let organization = Func::cust("coalesce")
        .arg(Expr::col(("r", "organisation_id")))
        .arg(Expr::col(("q", "organisation_id")))
        .arg(Expr::col(("o", "organisation_id")))
        .arg(Expr::col(("l", "organisation_id")));
    let role = |user: Expr, roles: &'static [&'static str]| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("public", "user_roles"))
                .and_where(Expr::col("user_id").eq(user))
                .and_where(Expr::col("role").is_in(roles.to_vec()))
                .take(),
        )
    };
    Query::select()
        .expr_as(Expr::col(("c", "lecturer_id")), "lecturer_id")
        .expr_as(Expr::col(("m", "user_id")), "client_id")
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "client_course_requests"),
            "q",
            Expr::col(("q", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "org",
            Expr::col(("org", "id"))
                .eq(organization)
                .and(Expr::col(("org", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "client_organisation_memberships"),
            "m",
            Expr::col(("m", "organisation_id"))
                .equals(("org", "id"))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "client",
            Expr::col(("client", "id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("client", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "teacher",
            Expr::col(("teacher", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("teacher", "active"))),
        )
        .and_where(Expr::col(("c", "status")).is_in(["confirmed", "cancelled"]))
        .and_where(
            uid()
                .eq(Expr::col(("m", "user_id")))
                .or(uid().eq(Expr::col(("c", "lecturer_id")))),
        )
        .and_where(
            Expr::col(("r", "organisation_id"))
                .is_null()
                .or(Expr::col(("r", "organisation_id")).equals(("org", "id"))),
        )
        .and_where(
            Expr::col(("q", "organisation_id"))
                .is_null()
                .or(Expr::col(("q", "organisation_id")).equals(("org", "id"))),
        )
        .and_where(
            Expr::col(("o", "organisation_id"))
                .is_null()
                .or(Expr::col(("o", "organisation_id")).equals(("org", "id"))),
        )
        .and_where(
            Expr::col(("l", "organisation_id"))
                .is_null()
                .or(Expr::col(("l", "organisation_id")).equals(("org", "id"))),
        )
        .and_where(role(Expr::col(("m", "user_id")), &["client"]))
        .and_where(role(
            Expr::col(("c", "lecturer_id")),
            &["lecturer", "senior_lecturer"],
        ))
        .take()
}
