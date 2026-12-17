use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
pub(super) fn authority() -> SelectStatement {
    Query::select()
        .columns([("r", "role"), ("p", "permission")])
        .from_as(("public", "user_roles"), "r")
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "p",
            c("p", "role").equals(("r", "role")),
        )
        .join_as(
            InnerJoin,
            ("private", "identity_scope"),
            "s",
            c("s", "actor").equals(("r", "user_id")),
        )
        .take()
}
pub(super) fn setup() -> SelectStatement {
    Query::select()
        .expr_as(Expr::val(true), "pending")
        .from_as(("private", "account_password_setup"), "p")
        .join_as(
            InnerJoin,
            ("private", "identity_scope"),
            "s",
            c("s", "actor").equals(("p", "user_id")),
        )
        .take()
}
pub(super) fn licence() -> SelectStatement {
    Query::select()
        .columns([("l", "starts_at"), ("l", "expires_at")])
        .expr_as(
            c("l", "terms").binary(PgBinOper::CastJsonField, "release_commit"),
            "licensed",
        )
        .expr_as(c("a", "release_commit"), "installed")
        .from_as(("private", "installation_verified_licence"), "l")
        .join_as(
            InnerJoin,
            ("private", "academy_course_access"),
            "a",
            c("a", "installation_id").equals(("l", "installation_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "identity_scope"),
            "s",
            c("s", "installation_id").equals(("l", "installation_id")),
        )
        .and_where(c("s", "edition").ne("internal"))
        .take()
}
pub(super) fn recent() -> SelectStatement {
    let own = c("q", "actor_id").equals(("s", "actor"));
    let destination = c("q", "email").equals(("s", "mail"));
    let local = c("q", "installation_id").equals(("s", "installation_id"));
    let cutoff = Expr::from(Func::cust("statement_timestamp"))
        .sub(Func::cust("make_interval").args([0, 0, 0, 0, 1].map(Expr::val)));
    let visible = c("q", "created_at")
        .gt(cutoff)
        .and(own.clone().or(destination.clone()).or(local.clone()))
        .or(destination
            .clone()
            .and(c("q", "status").is_in(["reserved", "cleanup"])));
    Query::select()
        .expr_as(own, "own")
        .expr_as(destination, "destination")
        .expr_as(local, "local_installation")
        .columns([("q", "created_at"), ("q", "mode"), ("q", "status")])
        .from_as(("private", "academy_account_requests"), "q")
        .join_as(
            CrossJoin,
            ("private", "identity_scope"),
            "s",
            Expr::val(true),
        )
        .and_where(c("s", "op").eq("reserve"))
        .and_where(visible)
        .take()
}
pub(super) fn pending() -> SelectStatement {
    Query::select()
        .columns([("m", "invitation_id"), ("m", "link_request_id")])
        .expr_as(c("i", "status"), "invitation_status")
        .column(("i", "created_at"))
        .expr_as(c("l", "status"), "link_status")
        .column(("l", "expires_at"))
        .from_as(("private", "company_participant_memberships"), "m")
        .join_as(
            InnerJoin,
            ("private", "identity_scope"),
            "s",
            c("s", "org")
                .equals(("m", "organisation_id"))
                .and(c("s", "target").equals(("m", "user_id"))),
        )
        .join_as(
            LeftJoin,
            ("public", "invitation_requests"),
            "i",
            c("i", "id")
                .equals(("m", "invitation_id"))
                .and(c("i", "requested_role").eq("participant")),
        )
        .join_as(
            LeftJoin,
            ("private", "company_participant_link_requests"),
            "l",
            c("l", "id").equals(("m", "link_request_id")),
        )
        .and_where(c("s", "op").eq("creation"))
        .take()
}
