//! Dispatch contacts and company scoped class projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn dispatch_attached() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "job_id"),
            ("d", "class_id"),
            ("d", "class_name"),
            ("d", "meeting_url"),
        ])
        .from_as(("private", "job_dispatch"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id"))
                .equals(("d", "job_id"))
                .and(Expr::col(("a", "organisation_id")).equals(("d", "organisation_id"))),
        )
        .and_where(may_see_class())
        .take()
}
pub(super) fn dispatch_companies() -> SelectStatement {
    Query::select()
        .column(("o", "id"))
        .from_as(("public", "organisations"), "o")
        .join_as(
            JoinType::CrossJoin,
            ("private", "market_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(
            Expr::col(("a", "manager")).or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "dashboard_memberships"), "m")
                    .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
                    .take(),
            )),
        )
        .take()
}
pub(super) fn dispatch_contacts() -> SelectStatement {
    let companies = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dispatch_companies"), "a")
            .and_where(Expr::col(("a", "id")).equals(("c", "organisation_id")))
            .take(),
    );
    let assigned = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "dispatch_scope"), "a")
        .and_where(Expr::col(("a", "organisation_id")).equals(("c", "organisation_id")))
        .and_where(
            Expr::col(("a", "teacher")).and(
                Expr::col(("a", "assigned"))
                    .and(Expr::col(("a", "released")).and(Expr::col(("a", "archived")).not())),
            ),
        )
        .take();
    Query::select()
        .columns([
            ("c", "organisation_id"),
            ("c", "id"),
            ("c", "name"),
            ("c", "email"),
            ("c", "phone"),
            ("c", "created_at"),
        ])
        .expr_as(
            Expr::col(("d", "organisation_id")).is_not_null(),
            "configured",
        )
        .expr_as(Expr::col(("d", "contact_id")), "default_id")
        .from_as(("public", "organisation_contacts"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("c", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_dispatch_settings"),
            "d",
            Expr::col(("d", "organisation_id")).equals(("c", "organisation_id")),
        )
        .and_where(Expr::col(("c", "archived_at")).is_null())
        .and_where(companies.or(Expr::exists(assigned)))
        .take()
}
pub(super) fn dispatch_course_contact() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("w", "contact_id")])
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_workspace_settings"),
            "w",
            Expr::col(("w", "run_id")).equals(("a", "course_run_id")),
        )
        .and_where(Expr::col(("a", "archived")).not())
        .and_where(may_see_class())
        .take()
}
pub(super) fn dispatch_classes() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "name"),
            ("c", "meeting_url"),
        ])
        .from_as(("private", "course_classes"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_companies"),
            "x",
            Expr::col(("x", "id")).equals(("c", "organisation_id")),
        )
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_installation"))
                .and_where(Expr::col("enabled"))
                .take(),
        ))
        .take()
}

fn may_see_class() -> Expr {
    Expr::col(("a", "manager"))
        .or(Expr::col(("a", "company")))
        .or(Expr::col(("a", "teacher"))
            .and(Expr::col(("a", "assigned")))
            .and(Expr::col(("a", "released"))))
}
