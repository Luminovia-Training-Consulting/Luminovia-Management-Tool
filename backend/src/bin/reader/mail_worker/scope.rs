use crate::commands::{setting, setting_uuid};
use crate::worker_login::worker_session;
use sea_query::JoinType::LeftJoin;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

pub(super) fn statement(login: &str) -> SelectStatement {
    let internal = Expr::col(("i", "edition")).eq("internal");
    let matches = Expr::col(("v", "terms"))
        .binary(PgBinOper::CastJsonField, "release_commit")
        .eq(Expr::col(("a", "release_commit")));
    let period = setting("luminovia.relay_period");
    let now = || Func::cust("statement_timestamp");
    let active = period
        .clone()
        .eq("active")
        .and(Expr::col(("v", "expires_at")).gt(now()));
    let grace = period
        .clone()
        .eq("grace")
        .and(Expr::col(("v", "expires_at")).lte(now()))
        .and(Expr::col(("v", "grace_until")).gt(now()));
    let external = matches
        .clone()
        .and(Expr::col(("v", "starts_at")).lte(now()))
        .and(active.or(grace));
    Query::select()
        .expr_as(internal.clone(), "internal")
        .expr_as(
            Expr::case(internal, Expr::val("active")).case(external, period),
            "licence",
        )
        .column(("a", "release_commit"))
        .expr_as(setting("luminovia.relay_operation"), "operation")
        .expr_as(setting_uuid("luminovia.relay_target"), "target")
        .expr_as(setting_uuid("luminovia.relay_token"), "token")
        .columns([
            ("v", "starts_at"),
            ("v", "expires_at"),
            ("v", "grace_until"),
        ])
        .expr_as(matches, "release_matches")
        .from_as(("private", "installation_identity"), "i")
        .join_as(
            LeftJoin,
            ("private", "academy_course_access"),
            "a",
            Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "installation_verified_licence"),
            "v",
            Expr::col(("v", "installation_id")).equals(("i", "installation_id")),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(
            Expr::col(("i", "installation_id")).eq(setting_uuid("luminovia.relay_installation")),
        )
        .and_where(worker_session(login))
        .take()
}
