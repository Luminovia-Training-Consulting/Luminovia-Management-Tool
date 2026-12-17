//! Learning client, run and session projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn learning_clients() -> SelectStatement {
    Query::select()
        .columns([("o", "id"), ("o", "name"), ("o", "company")])
        .from_as(("private", "learning_organisations"), "o")
        .join_as(
            JoinType::CrossJoin,
            ("private", "learning_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "staff")).or(Expr::col(("o", "company"))))
        .take()
}
pub(super) fn learning_runs_v2() -> SelectStatement {
    let assigned = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_teachers"), "x")
            .and_where(Expr::col(("x", "course_run_id")).equals(("r", "id")))
            .take(),
    );
    let customer_access = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_customer_runs"), "cr")
            .and_where(Expr::col(("cr", "id")).equals(("r", "id")))
            .take(),
    );
    let visible_customer = Expr::col(("access", "customer_visible"));
    let visible =
        Expr::col(("a", "staff")).or(Expr::col(("o", "company")).or(visible_customer.clone()));
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "published"),
            ("r", "archived_at"),
            ("r", "created_at"),
            ("t", "title"),
        ])
        .column(("a", "staff"))
        .expr_as(Expr::col(("access", "assigned")), "teacher")
        .column(("o", "company"))
        .expr_as(visible_customer, "customer_visible")
        .expr_as(
            Expr::case(visible.clone(), Expr::col(("o", "name"))),
            "organisation",
        )
        .expr_as(Expr::case(visible, Expr::col(("cl", "name"))), "class_name")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "learning_actor"),
            "a",
            Expr::val(true),
        )
        .join_lateral(
            JoinType::InnerJoin,
            Query::select()
                .expr_as(assigned, "assigned")
                .expr_as(customer_access, "customer_visible")
                .take(),
            "access",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_class_assignments"),
            "link",
            Expr::col(("link", "course_id"))
                .equals(("r", "id"))
                .and(Expr::col(("link", "organisation_id")).equals(("o", "id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_classes"),
            "cl",
            Expr::col(("cl", "id"))
                .equals(("link", "class_id"))
                .and(Expr::col(("cl", "organisation_id")).equals(("o", "id"))),
        )
        .and_where(
            Expr::col(("a", "staff")).or(Expr::col(("r", "archived_at"))
                .is_null()
                .and(Expr::col(("o", "company")).or(Expr::col(("access", "assigned"))))),
        )
        .take()
}
pub(super) fn learning_slots() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_runs_v2"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}
