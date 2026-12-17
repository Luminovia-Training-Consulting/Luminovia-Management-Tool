use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn evaluation_courses() -> SelectStatement {
    let customer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_customer_runs"), "x")
            .and_where(Expr::col(("x", "id")).equals(("s", "id")))
            .take(),
    );
    let premium = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "profile_premium"), "p")
            .and_where(Expr::col(("p", "id")).equals(("o", "id")))
            .take(),
    );
    let fenced = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_fenced_runs"), "f")
            .and_where(Expr::col(("f", "id")).equals(("r", "id")))
            .take(),
    );
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "manager"),
            ("s", "client"),
            ("s", "teacher"),
            ("s", "learner"),
            ("s", "organisation_id"),
            ("t", "title"),
            ("o", "name"),
            ("i", "edition"),
            ("i", "expires_at"),
        ])
        .expr_as(
            Expr::col(("u", "email_confirmed_at")).is_not_null(),
            "verified",
        )
        .expr_as(Expr::col(("u", "id")), "actor")
        .expr_as(customer, "customer")
        .from_as(("private", "delivery_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).eq(uid()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("s", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(
            Expr::col(("s", "manager")).or(Expr::col(("s", "client"))
                .or(Expr::col(("s", "teacher")).or(Expr::col(("s", "learner"))))),
        )
        .and_where(
            Expr::col(("i", "edition"))
                .eq("internal")
                .and(premium)
                .or(Expr::col(("i", "edition")).ne("internal").and(
                    Expr::col(("i", "licensed_release"))
                        .equals(("i", "installed_release"))
                        .and(
                            Expr::col(("i", "modules"))
                                .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")),
                        ),
                )),
        )
        .and_where(fenced.not())
        .take()
}
pub(super) fn evaluation_slots() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "ends_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "evaluation_courses"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}
pub(super) fn evaluation_lecturers() -> SelectStatement {
    let role = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    let blocked = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_lecturer_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
            .and_where(Expr::col(("b", "blocked")))
            .take(),
    );
    let instructor = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "academy_course_instructors"), "a")
            .and_where(Expr::col(("a", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("a", "course_id")).equals(("r", "id")))
            .and_where(Expr::col(("a", "instructor_id")).equals(("p", "id")))
            .and_where(Expr::col(("a", "released_at")).is_null())
            .take(),
    );
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("private", "evaluation_courses"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(role)
        .and_where(blocked.not())
        .and_where(Expr::col(("r", "edition")).eq("internal").or(instructor))
        .take()
}
