use crate::commands::{path, setting, setting_uuid};
use sea_query::JoinType::CrossJoin;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

pub(super) fn learning_notice_request() -> SelectStatement {
    let now = || Func::cust("statement_timestamp");
    let licensed = Expr::col(("i", "licensed_release"))
        .equals(("i", "installed_release"))
        .and(Expr::col(("i", "starts_at")).lte(now()))
        .and(Expr::col(("i", "expires_at")).gt(now()));
    let revision: Expr = Func::cust("nullif")
        .arg(setting("luminovia.learning_notice_revision"))
        .arg("")
        .into();
    Query::select()
        .expr_as(Expr::col(("a", "id")), "actor")
        .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
        .expr_as(Func::coalesce([licensed, Expr::val(false)]), "licensed")
        .expr_as(path(), "route")
        .expr_as(setting("luminovia.learning_notice_kind"), "kind")
        .expr_as(setting_uuid("luminovia.learning_notice_run"), "run_id")
        .expr_as(setting_uuid("luminovia.learning_notice_row"), "row_id")
        .expr_as(
            setting_uuid("luminovia.learning_notice_resource"),
            "resource_id",
        )
        .expr_as(setting_uuid("luminovia.learning_notice_person"), "person")
        .expr_as(revision.cast_as("integer"), "revision")
        .expr_as(setting("luminovia.learning_notice_qualifier"), "qualifier")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .take()
}
