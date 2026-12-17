//! Participant and teaching projections for readiness.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn start_people() -> SelectStatement {
    let allocations = Query::select()
        .columns(["run_id", "lecturer_id"])
        .from(("private", "training_allocations"))
        .distinct()
        .take();
    Query::select()
        .columns([("x", "run_id"), ("p", "id"), ("p", "display_name")])
        .expr_as(Expr::col(("h", "id")).is_not_null(), "acknowledged")
        .expr_as(Expr::col(("m", "lecturer_id")).is_not_null(), "has_file")
        .expr_as(
            Expr::case(
                Expr::col(("p", "id"))
                    .eq(Func::cust("auth.uid"))
                    .or(Expr::col(("a", "manager"))),
                Expr::col(("o", "revision")),
            ),
            "revision",
        )
        .expr_as(
            Expr::case(
                Expr::col(("p", "id"))
                    .eq(Func::cust("auth.uid"))
                    .or(Expr::col(("a", "manager"))),
                Expr::col(("v", "id")),
            ),
            "file_id",
        )
        .expr_as(
            Expr::case(
                Expr::col(("p", "id"))
                    .eq(Func::cust("auth.uid"))
                    .or(Expr::col(("a", "manager"))),
                Expr::col(("v", "original_name")),
            ),
            "file_name",
        )
        .from_subquery(allocations, "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("x", "lecturer_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_readiness_settings"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("x", "run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_instruction_receipts"),
            "h",
            Expr::col(("h", "course_run_id"))
                .equals(("x", "run_id"))
                .and(Expr::col(("h", "user_id")).equals(("p", "id")))
                .and(Expr::col(("h", "instruction_version")).eq(Func::coalesce([
                    Expr::col(("s", "instruction_version")),
                    Expr::val(1),
                ]))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_teaching_outlines"),
            "o",
            Expr::col(("o", "course_run_id"))
                .equals(("x", "run_id"))
                .and(Expr::col(("o", "lecturer_id")).equals(("p", "id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_outlines"),
            "m",
            Expr::col(("m", "run_id"))
                .equals(("x", "run_id"))
                .and(Expr::col(("m", "lecturer_id")).equals(("p", "id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("o", "version_id"))
                .and(Expr::col(("m", "lecturer_id")).is_not_null()),
        )
        .take()
}

pub(super) fn start_teaching() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .expr_as(Expr::col(("j", "id")), "job_id")
        .columns([("j", "title"), ("j", "time_zone"), ("j", "delivery_type")])
        .expr_as(Expr::col(("r", "id")), "course_run_id")
        .expr_as(
            Expr::case(
                Expr::col(("vis", "id")).is_not_null(),
                Expr::col(("j", "customer_name")),
            )
            .finally(Expr::val("")),
            "customer_name",
        )
        .expr_as(
            Expr::case(
                Expr::col(("vis", "id")).is_not_null(),
                Expr::col(("j", "location")),
            )
            .finally(Expr::val("")),
            "location",
        )
        .expr_as(Expr::col(("vis", "id")).is_not_null(), "customer")
        .columns([
            ("p", "materials_ready"),
            ("p", "location_ready"),
            ("p", "contact_ready"),
            ("p", "version"),
        ])
        .expr_as(
            Expr::from(Func::coalesce([
                Expr::col(("l", "enabled")),
                Expr::val(false),
            ]))
            .and(Expr::col(("o", "id")).is_not_null()),
            "materials",
        )
        .expr_as(
            Func::coalesce([
                Expr::col(("b", "activation")).and(Expr::col(("b", "enabled"))),
                Expr::val(false),
            ]),
            "premium",
        )
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_visible_jobs"),
            "access",
            Expr::col(("access", "id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reader_customer_jobs"),
            "vis",
            Expr::col(("vis", "id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("j", "course_run_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "platform_lms_settings"),
            "l",
            Expr::col(("l", "singleton")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_premium_settings"),
            "b",
            Expr::col(("b", "organisation_id")).equals(("o", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "teaching_preparation"),
            "p",
            Expr::col(("p", "claim_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("a", "internal")))
        .and_where(Expr::col(("a", "lecturer")))
        .and_where(Expr::col(("s", "lecturer_id")).equals(("a", "id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take()
}
