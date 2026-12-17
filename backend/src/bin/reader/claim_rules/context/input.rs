//! Request pins are accepted only on the dedicated command session.
use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn input(login: &str) -> SelectStatement {
    let actor = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "market_actor"))
            .take(),
    );
    Query::select()
        .expr_as(setting_uuid("luminovia.claim_job"), "job")
        .expr_as(setting_uuid("luminovia.claim_person"), "person")
        .expr_as(setting_uuid("luminovia.claim_request"), "request_id")
        .expr_as(path(), "route")
        .and_where(Expr::custom_keyword("SESSION_USER").eq(Expr::val(login).cast_as("name")))
        .and_where(actor)
        .take()
}
