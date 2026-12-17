use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let learners = Query::select()
        .column(("e", "user_id"))
        .from_as(("private", "lw_authorized"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("a", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).equals(("a", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(Expr::col(("a", "op")).is_in(["results", "roster"]))
        .take();

    let teachers = Query::select()
        .expr_as(Expr::col(("j", "lecturer_id")), "user_id")
        .from_as(("private", "lw_authorized"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "b",
            Expr::col(("b", "course_run_id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "j",
            Expr::col(("j", "job_id"))
                .equals(("b", "id"))
                .and(Expr::col(("j", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("j", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"])),
        )
        .and_where(Expr::col(("a", "op")).eq("roster"))
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "company_lecturer_blocks"), "x")
                    .and_where(Expr::col(("x", "organisation_id")).equals(("a", "organisation_id")))
                    .and_where(Expr::col(("x", "lecturer_id")).equals(("p", "id")))
                    .and_where(Expr::col(("x", "blocked")))
                    .take(),
            )
            .not(),
        )
        .and_where(
            Expr::col(("a", "edition")).eq("internal").or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "academy_course_instructors"), "t")
                    .and_where(Expr::col(("t", "course_id")).equals(("a", "id")))
                    .and_where(Expr::col(("t", "instructor_id")).equals(("p", "id")))
                    .and_where(Expr::col(("t", "claim_id")).equals(("j", "id")))
                    .and_where(Expr::col(("t", "released_at")).is_null())
                    .take(),
            )),
        )
        .take();

    let subject = Query::select()
        .columns([("a", "id"), ("a", "organisation_id"), ("s", "user_id")])
        .from_as(("private", "lw_authorized"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lw_subjects"),
            "s",
            Expr::col(("a", "deployment"))
                .equals(("s", "registration_id"))
                .and(Expr::col(("a", "subject")).equals(("s", "subject_id"))),
        )
        .and_where(Expr::col(("a", "op")).eq("score"))
        .take();

    let learners_in_subject = Query::select()
        .column("user_id")
        .from(("private", "lw_subject"))
        .take();
    let learner_profile = Query::select()
        .column("id")
        .from(("public", "profiles"))
        .and_where(Expr::col("active"))
        .and_where(Expr::col("id").in_subquery(learners_in_subject.clone()))
        .take();
    let learner_role = Query::select()
        .column("user_id")
        .from(("public", "user_roles"))
        .and_where(Expr::col("role").eq("participant"))
        .and_where(Expr::col("user_id").in_subquery(learners_in_subject.clone()))
        .take();
    let membership = Query::select()
        .column("user_id")
        .from(("private", "company_participant_memberships"))
        .and_where(Expr::col("status").eq("active"))
        .and_where(
            Expr::tuple([Expr::col("user_id"), Expr::col("organisation_id")]).in_subquery(
                Query::select()
                    .columns(["user_id", "organisation_id"])
                    .from(("private", "lw_subject"))
                    .take(),
            ),
        )
        .take();
    let enrolment = Query::select()
        .column("user_id")
        .from(("public", "course_enrolments"))
        .and_where(Expr::col("status").is_in(["enrolled", "completed"]))
        .and_where(
            Expr::tuple([Expr::col("user_id"), Expr::col("course_run_id")]).in_subquery(
                Query::select()
                    .columns(["user_id", "id"])
                    .from(("private", "lw_subject"))
                    .take(),
            ),
        )
        .take();

    vec![
        ("learners", learners, "select"),
        ("teachers", teachers, "select"),
        ("subject", subject, "select"),
        ("learner_profile", learner_profile, "select,update(id)"),
        ("learner_role", learner_role, "select,update(user_id)"),
        ("membership", membership, "select,update(user_id)"),
        ("enrolment", enrolment, "select,update(user_id)"),
    ]
}
