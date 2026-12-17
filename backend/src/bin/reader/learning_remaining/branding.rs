use crate::commands::{path, uid};
use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

pub(super) fn learning_completion_brand_facts() -> SelectStatement {
    let now = || Func::cust("statement_timestamp");
    let commit = Expr::col(("l", "terms")).binary(PgBinOper::CastJsonField, "release_commit");
    Query::select()
        .expr_as(Expr::col(("b", "name")), "override_name")
        .expr_as(Expr::col(("b", "short_name")), "override_short_name")
        .expr_as(Expr::col(("b", "theme_color")), "override_theme_color")
        .expr_as(Expr::col(("r", "name")), "release_name")
        .expr_as(Expr::col(("r", "short_name")), "release_short_name")
        .expr_as(Expr::col(("r", "theme_color")), "release_theme_color")
        .from_as(("private", "ws_writer"), "a")
        .join_as(
            CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .join_as(
            InnerJoin,
            ("private", "installation_verified_licence"),
            "l",
            Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "academy_course_access"),
            "s",
            Expr::col(("s", "installation_id"))
                .equals(("i", "installation_id"))
                .and(Expr::col(("s", "release_commit")).eq(commit)),
        )
        .join_as(
            CrossJoin,
            ("private", "academy_public_branding"),
            "b",
            Expr::val(true),
        )
        .join_as(
            LeftJoin,
            ("private", "academy_pdf_release_brand"),
            "r",
            Expr::col(("r", "installation_id"))
                .equals(("i", "installation_id"))
                .and(Expr::col(("r", "release_commit")).equals(("s", "release_commit"))),
        )
        .and_where(path().eq("/rpc/academy_learning_action"))
        .and_where(Expr::col(("a", "operation")).eq("completion_issue"))
        .and_where(Expr::col(("a", "learner")))
        .and_where(Expr::col(("a", "writable")))
        .and_where(Expr::col(("a", "premium")))
        .and_where(Expr::col(("a", "actor")).eq(uid()))
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("i", "edition")).ne("internal"))
        .and_where(Expr::col(("b", "singleton")))
        .and_where(Expr::col(("l", "starts_at")).lte(now()))
        .and_where(Expr::col(("l", "expires_at")).gt(now()))
        .take()
}
