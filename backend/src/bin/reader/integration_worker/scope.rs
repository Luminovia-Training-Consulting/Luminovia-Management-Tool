//! Company integration credential validation and run scoping.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn company() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("public", "organisations"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(
            Expr::col("id").in_subquery(
                Query::select()
                    .column("organisation_id")
                    .from(("private", "ciw_credential"))
                    .take(),
            ),
        )
        .take()
}
pub(super) fn key() -> SelectStatement {
    Query::select()
        .columns([
            ("k", "id"),
            ("k", "window_started_at"),
            ("k", "window_requests"),
            ("k", "last_used_at"),
        ])
        .from_as(("private", "company_integration_keys"), "k")
        .and_where(Expr::col(("k", "revoked_at")).is_null())
        .and_where(Expr::col(("k", "expires_at")).gt(sea_query::Func::cust("clock_timestamp")))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "ciw_credential"), "c")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "ciw_company"),
                    "o",
                    Expr::col(("o", "id")).equals(("c", "organisation_id")),
                )
                .and_where(Expr::col(("c", "id")).equals(("k", "id")))
                .and_where(Expr::col(("c", "organisation_id")).equals(("k", "organisation_id")))
                .and_where(Expr::col(("c", "issued_by")).equals(("k", "issued_by")))
                .and_where(Expr::col(("c", "purpose")).equals(("k", "purpose")))
                .take(),
        ))
        .and_where(super::identity::proof())
        .take()
}
pub(super) fn scope() -> SelectStatement {
    let used = sea_query::Func::cust("nullif")
        .arg(crate::commands::setting("luminovia.ciw_used"))
        .arg("")
        .cast_as("timestamptz");
    Query::select()
        .column(("c", sea_query::Asterisk))
        .expr_as(crate::commands::setting_uuid("luminovia.ciw_run"), "course")
        .from_as(("private", "ciw_credential"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "ciw_key"),
            "k",
            Expr::col(("k", "id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("k", "last_used_at")).eq(used))
        .and_where(Expr::col(("k", "window_requests")).between(1, 60))
        .take()
}
pub(super) fn index() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("t", "title"), ("r", "time_zone")])
        .from_as(("private", "ciw_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "organisation_id")).equals(("s", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(Expr::col(("s", "purpose")).eq("course-index"))
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(Expr::col(("r", "published")))
        .take()
}
pub(super) fn run() -> SelectStatement {
    Query::select()
        .columns(["id", "organisation_id"])
        .from(("public", "course_runs"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(Expr::col("published"))
        .and_where(
            Expr::tuple([Expr::col("id"), Expr::col("organisation_id")]).in_subquery(
                Query::select()
                    .columns(["course", "organisation_id"])
                    .from(("private", "ciw_scope"))
                    .and_where(Expr::col("purpose").is_in(["course-report", "course-enrolment"]))
                    .take(),
            ),
        )
        .take()
}
