//! Access-filtered source rows. No aggregate or status calculation in the views.
use super::Projection;
mod history {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn learning_quizzes() -> SelectStatement {
        Query::select()
            .columns([
                ("q", "run_id"),
                ("q", "user_id"),
                ("q", "score"),
                ("q", "passed"),
            ])
            .from_as(("private", "course_quiz_attempts"), "q")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_roster"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("q", "run_id"))
                    .and(Expr::col(("e", "user_id")).equals(("q", "user_id"))),
            )
            .and_where(Expr::col(("e", "staff")).or(Expr::col(("e", "teacher"))))
            .take()
    }

    pub(super) fn learning_grade_history() -> SelectStatement {
        Query::select()
            .columns([
                ("g", "run_id"),
                ("g", "user_id"),
                ("g", "revision"),
                ("g", "grade_percent"),
            ])
            .from_as(("private", "learning_roster"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_gradebook_revisions"),
                "g",
                Expr::col(("g", "run_id"))
                    .equals(("e", "course_run_id"))
                    .and(Expr::col(("g", "user_id")).equals(("e", "user_id"))),
            )
            .and_where(Expr::col(("e", "staff")).or(Expr::col(("e", "teacher"))))
            .take()
    }

    pub(super) fn learning_submission_history() -> SelectStatement {
        Query::select()
            .columns([("a", "run_id"), ("t", "user_id")])
            .expr_as(Expr::col(("t", "id")), "attempt_id")
            .columns([("v", "version"), ("v", "state")])
            .from_as(("private", "course_assignments"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_assignment_attempts"),
                "t",
                Expr::col(("t", "assignment_id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_roster"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("a", "run_id"))
                    .and(Expr::col(("e", "user_id")).equals(("t", "user_id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_assignment_reviews"),
                "v",
                Expr::col(("v", "attempt_id"))
                    .equals(("t", "id"))
                    .and(Expr::col(("v", "state")).ne("draft")),
            )
            .and_where(Expr::col(("e", "staff")).or(Expr::col(("e", "teacher"))))
            .take()
    }
}
mod identity {
    use crate::commands::{scalar_field, uid};
    use crate::reader_scope::{grant, teaching_role};
    use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn source(table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("private", table), alias)
            .take()
    }
    pub(super) fn learning_actor() -> SelectStatement {
        Query::select()
            .column(("p", "time_zone"))
            .expr_as(teaching_role(), "personal")
            .expr_as(grant("courses.manage"), "staff")
            .from_as(("public", "profiles"), "p")
            .join_as(
                CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                LeftJoin,
                ("private", "platform_lms_settings"),
                "s",
                c("s", "singleton").equals(("i", "singleton")),
            )
            .and_where(c("p", "id").eq(uid()))
            .and_where(scalar_field("reader_identity", "operational"))
            .and_where(c("i", "edition").ne("internal").or(c("s", "enabled")))
            .take()
    }
    pub(super) fn learning_organisations() -> SelectStatement {
        let membership = source("reader_lms_clients", "x")
            .and_where(c("x", "organisation_id").equals(("o", "id")))
            .take();
        let premium = source("company_premium_settings", "s")
            .and_where(c("s", "organisation_id").equals(("o", "id")))
            .and_where(c("s", "enabled"))
            .and_where(c("s", "activation"))
            .take();
        let now = || Func::cust("statement_timestamp");
        let external = c("i", "edition")
            .ne("internal")
            .and(c("i", "starts_at").lte(now()))
            .and(c("i", "grace_until").gt(now()))
            .and(c("i", "licensed_release").equals(("i", "installed_release")))
            .and(c("i", "modules").eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")));
        Query::select()
            .columns([("o", "id"), ("o", "name"), ("i", "edition")])
            .expr_as(Expr::exists(membership), "company")
            .from_as(("public", "organisations"), "o")
            .join_as(
                CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(c("o", "archived_at").is_null())
            .and_where(Expr::exists(source("learning_actor", "a")))
            .and_where(
                c("i", "edition")
                    .eq("internal")
                    .and(Expr::exists(premium))
                    .or(external),
            )
            .take()
    }
    pub(super) fn learning_teachers() -> SelectStatement {
        let blocked = source("company_lecturer_blocks", "b")
            .and_where(c("b", "organisation_id").equals(("o", "id")))
            .and_where(c("b", "lecturer_id").equals(("c", "lecturer_id")))
            .and_where(c("b", "blocked"))
            .take();
        let instructor = source("academy_course_instructors", "t")
            .and_where(c("t", "course_id").equals(("r", "id")))
            .and_where(c("t", "instructor_id").equals(("c", "lecturer_id")))
            .and_where(c("t", "claim_id").equals(("c", "id")))
            .and_where(c("t", "released_at").is_null())
            .take();
        Query::select()
            .column(("j", "course_run_id"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                c("c", "job_id").equals(("j", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                c("r", "id").equals(("j", "course_run_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_organisations"),
                "o",
                c("o", "id").equals(("r", "organisation_id")),
            )
            .and_where(c("c", "status").eq("confirmed"))
            .and_where(c("c", "lecturer_id").eq(uid()))
            .and_where(Expr::exists(
                source("learning_actor", "a")
                    .and_where(c("a", "personal"))
                    .take(),
            ))
            .and_where(Expr::exists(blocked).not())
            .and_where(
                c("o", "edition")
                    .eq("internal")
                    .or(Expr::exists(instructor)),
            )
            .take()
    }
}
mod pins {
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    fn staff_or_teacher() -> Expr {
        Expr::col(("e", "staff")).or(Expr::col(("e", "teacher")))
    }
    pub(super) fn learning_pin_numbers() -> SelectStatement {
        let roster = Query::select()
            .expr(1)
            .from_as(("private", "learning_roster"), "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("p", "run_id")))
            .and_where(staff_or_teacher())
            .take();
        Query::select()
            .columns([("p", "run_id"), ("p", "revision")])
            .from_as(("private", "lms_course_competency_pins"), "p")
            .and_where(Expr::exists(roster))
            .take()
    }
    pub(super) fn learning_pinned_decisions() -> SelectStatement {
        Query::select()
            .columns([
                ("d", "run_id"),
                ("d", "user_id"),
                ("d", "competency_id"),
                ("pin", "revision"),
            ])
            .from_as(("private", "learning_roster"), "e")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("e", "course_run_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "lms_course_competency_pins"),
                "pin",
                Expr::col(("pin", "run_id")).equals(("r", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "lms_competency_frameworks"),
                "f",
                Expr::col(("f", "id"))
                    .equals(("pin", "framework_id"))
                    .and(Expr::col(("f", "organisation_id")).equals(("r", "organisation_id"))),
            )
            .join_as(
                InnerJoin,
                ("private", "lms_competency_decisions"),
                "d",
                Expr::col(("d", "run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("d", "user_id")).equals(("e", "user_id")))
                    .and(Expr::col(("d", "pin_revision")).equals(("pin", "revision"))),
            )
            .and_where(staff_or_teacher())
            .take()
    }
}
mod roster {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn learning_roster() -> SelectStatement {
        let active = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "profiles"), "p")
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
                Expr::col(("m", "user_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("p", "id")).equals(("e", "user_id")))
            .and_where(Expr::col(("p", "active")).eq(true))
            .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("m", "status")).eq("active"))
            .take();
        Query::select()
            .columns([
                ("e", "course_run_id"),
                ("e", "user_id"),
                ("e", "status"),
                ("r", "staff"),
                ("r", "teacher"),
            ])
            .from_as(("public", "course_enrolments"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_runs_v2"),
                "r",
                Expr::col(("r", "id")).equals(("e", "course_run_id")),
            )
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .and_where(Expr::exists(active))
            .take()
    }
    pub(super) fn learning_certificates() -> SelectStatement {
        Query::select()
            .column(("c", "run_id"))
            .from_as(("private", "course_completion_records"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_roster"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("c", "run_id"))
                    .and(Expr::col(("e", "user_id")).equals(("c", "user_id"))),
            )
            .and_where(Expr::col(("c", "revoked_at")).is_null())
            .take()
    }
    pub(super) fn learning_marks() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "course_run_id"),
                ("s", "ends_at"),
                ("m", "register_status"),
                ("m", "state"),
            ])
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_attendance"),
                "m",
                Expr::col(("m", "session_id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_roster"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("s", "course_run_id"))
                    .and(Expr::col(("e", "user_id")).equals(("m", "user_id"))),
            )
            .take()
    }
}
mod runs {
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
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("learning_actor", identity::learning_actor()),
    built_view!("learning_organisations", identity::learning_organisations()),
    built_view!("learning_teachers", identity::learning_teachers()),
    built_view!("learning_clients", runs::learning_clients()),
    built_view!("learning_runs_v2", runs::learning_runs_v2()),
    built_view!("learning_slots", runs::learning_slots()),
    built_view!("learning_roster", roster::learning_roster()),
    built_view!("learning_certificates", roster::learning_certificates()),
    built_view!("learning_marks", roster::learning_marks()),
    built_view!("learning_quizzes", history::learning_quizzes()),
    built_view!("learning_grade_history", history::learning_grade_history()),
    built_view!(
        "learning_submission_history",
        history::learning_submission_history()
    ),
    built_view!("learning_pin_numbers", pins::learning_pin_numbers()),
    built_view!(
        "learning_pinned_decisions",
        pins::learning_pinned_decisions()
    ),
];

#[test]
fn learning_run_names_share_the_access_check_without_widening_run_scope() {
    use sea_query::PostgresQueryBuilder;
    let sql = runs::learning_runs_v2().to_string(PostgresQueryBuilder);
    assert_eq!(
        sql.matches(r#""private"."reader_customer_runs""#).count(),
        1
    );
    assert!(sql.contains(r#"THEN "o"."name" END) AS "organisation""#));
    assert!(sql.contains(r#"THEN "cl"."name" END) AS "class_name""#));
    let gate = sql.rsplit_once(" WHERE ").unwrap().1;
    assert!(gate.contains(r#""r"."archived_at" IS NULL"#));
    assert!(gate.contains(r#""access"."assigned""#));
    assert!(!gate.contains("customer_visible"));
}
