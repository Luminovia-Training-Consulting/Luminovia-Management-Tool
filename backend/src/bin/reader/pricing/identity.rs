//! Personal ledger, pricing capability, and eligible teacher facts.
use crate::{
    commands::{allowed, uid},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

pub(super) fn pricing_personal() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("l", "currency"),
            ("l", "lecturer_net_total_amount"),
            ("l", "training_snapshot"),
        ])
        .from_as(("private", "claim_revenue_ledger"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("l", "claim_id")),
        )
        .and_where(Expr::col(("c", "lecturer_id")).eq(scalar(Query::select().expr(uid()).take())))
        .and_where(scalar(
            Query::select()
                .column("operational")
                .from(("private", "reader_identity"))
                .take(),
        ))
        .and_where(Expr::col(("l", "training_snapshot")).is_not_null())
        .take()
}

pub(super) fn pricing_admin() -> SelectStatement {
    Query::select()
        .expr_as(grant("finance.gross.read"), "allowed")
        .take()
}

pub(super) fn pricing_capabilities() -> SelectStatement {
    let configured = exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "compensation_policy"))
            .take(),
    );
    let member = exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "dashboard_memberships"))
            .take(),
    );
    let price_own = Expr::col(("i", "edition"))
        .eq("internal")
        .and(grant("jobs.manage"))
        .and(grant("courses.manage"))
        .and(grant("courses.pricing.manage"));
    Query::select()
        .column(("i", "edition"))
        .expr_as(Expr::col(("a", "allowed")), "gross")
        .expr_as(configured, "configured")
        .expr_as(member, "member")
        .expr_as(grant("users.roles.manage"), "roles")
        .expr_as(grant("organisations.manage"), "organisations")
        .expr_as(price_own, "price_own")
        .from_as(("private", "installation_identity"), "i")
        .join_as(
            JoinType::CrossJoin,
            ("private", "pricing_admin"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "singleton")))
        .take()
}

pub(super) fn pricing_teachers() -> SelectStatement {
    let senior = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).eq("senior_lecturer"))
            .take(),
    );
    let lecturer = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    Query::select()
        .column(("p", "id"))
        .expr_as(senior, "senior")
        .columns([
            ("c", "mode"),
            ("c", "percent"),
            ("c", "daily_rate"),
            ("c", "currency"),
            ("c", "version"),
        ])
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_compensation"),
            "c",
            Expr::col(("c", "user_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(lecturer)
        .and_where(allowed("pricing_admin"))
        .take()
}

fn scalar(query: SelectStatement) -> Expr {
    Expr::SubQuery(None, Box::new(query.into()))
}
