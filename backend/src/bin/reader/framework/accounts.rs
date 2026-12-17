use crate::{
    commands::scalar_field,
    reader_scope::{grant, operational},
};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn contract_staff() -> SelectStatement {
    let staff = Query::select()
        .expr(1)
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in(["admin", "management"]))
        .take();
    Query::select()
        .expr_as(
            grant("contracts.manage")
                .and(Expr::exists(staff))
                .and(operational()),
            "allowed",
        )
        .take()
}

pub(super) fn contract_accounts() -> SelectStatement {
    let eligible = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("u", "role")).is_in([
            "lecturer",
            "senior_lecturer",
            "admin",
            "owner",
        ]))
        .take();
    Query::select()
        .column(("p", "id"))
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(scalar_field("contract_staff", "allowed"))
        .and_where(Expr::exists(eligible))
        .take()
}
