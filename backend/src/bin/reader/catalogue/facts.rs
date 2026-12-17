//! Company, lecturer and takeover facts used by catalogue administration.
use crate::commands::scalar_field;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn catalogue_topics() -> SelectStatement {
    Query::select()
        .columns([("t", "topic_id"), ("t", "verified")])
        .from_as(("public", "lecturer_topics"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "catalogue_people"),
            "p",
            Expr::col(("p", "id")).equals(("t", "user_id")),
        )
        .and_where(scalar_field("catalogue_actor", "verify"))
        .take()
}
pub(super) fn catalogue_company() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "name"),
            ("c", "country"),
            ("c", "time_zone"),
            ("c", "industry"),
            ("c", "city"),
            ("c", "tags"),
            ("c", "archived_at"),
            ("n", "private_notes"),
        ])
        .from_as(("public", "organisations"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "catalogue_actor"),
            "a",
            Expr::col(("a", "target"))
                .equals(("c", "id"))
                .and(Expr::col(("a", "companies"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisation_private_details"),
            "n",
            Expr::col(("n", "organisation_id")).equals(("c", "id")),
        )
        .take()
}
pub(super) fn catalogue_visibility() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("d", "lead_hours")), "default_hours")
        .columns([("p", "mode"), ("p", "lead_hours"), ("p", "revision")])
        .from_as(("private", "catalogue_company"), "c")
        .join_as(
            JoinType::CrossJoin,
            ("private", "assignment_customer_policy"),
            "d",
            sea_query::Condition::all(),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "organisation_assignment_customer_policies"),
            "p",
            Expr::col(("p", "organisation_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "archived_at")).is_null())
        .and_where(scalar_field("catalogue_actor", "jobs"))
        .take()
}
pub(super) fn catalogue_licence() -> SelectStatement {
    let one_member = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dashboard_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
            .take(),
    );
    let no_other = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dashboard_memberships"), "other")
            .and_where(Expr::col(("other", "organisation_id")).ne(Expr::col(("o", "id"))))
            .take(),
    )
    .not();
    Query::select()
        .columns([
            ("o", "id"),
            ("p", "enabled"),
            ("p", "activation"),
            ("p", "self_service"),
            ("p", "version"),
        ])
        .expr_as(
            Expr::col(("a", "companies"))
                .and(Expr::col(("a", "admin")).or(Expr::col(("a", "management")))),
            "staff",
        )
        .from_as(("private", "catalogue_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_premium_settings"),
            "p",
            Expr::col(("p", "organisation_id")).equals(("o", "id")),
        )
        .and_where(Expr::col(("a", "lms")))
        .and_where(
            Expr::col(("a", "companies"))
                .and(Expr::col(("a", "admin")).or(Expr::col(("a", "management"))))
                .or(one_member.and(no_other)),
        )
        .take()
}
pub(super) fn takeover_people() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "lecturer_takeover_exemptions"), "e")
                    .and_where(Expr::col(("e", "lecturer_id")).equals(("p", "id")))
                    .take(),
            ),
            "exempt",
        )
        .from_as(("private", "catalogue_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::col(("a", "admin")).or(Expr::col(("a", "owner"))))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        ))
        .take()
}
pub(super) fn takeover_companies() -> SelectStatement {
    Query::select()
        .column(("o", "id"))
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "organisation_takeover_exemptions"), "e")
                    .and_where(Expr::col(("e", "organisation_id")).equals(("o", "id")))
                    .take(),
            ),
            "exempt",
        )
        .from_as(("private", "catalogue_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("a", "admin")).or(Expr::col(("a", "owner"))))
        .take()
}
pub(super) fn other_active_admin() -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "user_roles"), "u")
                    .join_as(
                        JoinType::InnerJoin,
                        ("public", "profiles"),
                        "p",
                        Expr::col(("p", "id"))
                            .equals(("u", "user_id"))
                            .and(Expr::col(("p", "active"))),
                    )
                    .and_where(Expr::col(("u", "role")).is_in(["admin", "owner"]))
                    .and_where(Expr::col(("u", "user_id")).ne(Expr::col(("a", "target"))))
                    .take(),
            ),
            "available",
        )
        .from_as(("private", "catalogue_actor"), "a")
        .and_where(Expr::col(("a", "roles")))
        .take()
}
