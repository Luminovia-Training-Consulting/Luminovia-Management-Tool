//! Readiness contact projection, expressed as a typed SeaQuery statement.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn start_contacts() -> SelectStatement {
    let indexed = Query::select()
        .column("id")
        .from(("private", "start_run_index_v2"))
        .take();
    let teaching = Query::select()
        .column("course_run_id")
        .from(("private", "start_teaching"))
        .and_where(Expr::col("customer"))
        .take();
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([("c", "id"), ("c", "name"), ("c", "email"), ("c", "phone")])
        .expr_as(Expr::col(("w", "contact_id")), "own_id")
        .expr_as(Expr::col(("d", "organisation_id")), "configured")
        .expr_as(Expr::col(("d", "contact_id")), "default_id")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisation_contacts"),
            "c",
            Expr::col(("c", "organisation_id"))
                .equals(("o", "id"))
                .and(Expr::col(("c", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_workspace_settings"),
            "w",
            Expr::col(("w", "run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_dispatch_settings"),
            "d",
            Expr::col(("d", "organisation_id")).equals(("o", "id")),
        )
        .and_where(
            Expr::col(("r", "id"))
                .in_subquery(indexed)
                .or(Expr::col(("r", "id")).in_subquery(teaching)),
        )
        .take()
}
