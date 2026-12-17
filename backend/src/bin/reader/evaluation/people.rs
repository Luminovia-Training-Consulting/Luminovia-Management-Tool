use crate::commands::uid;
use sea_query::JoinType::{InnerJoin, LeftJoin};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn evaluation_participants() -> SelectStatement {
    let participant = Expr::exists(
        Query::select()
            .expr(1)
            .from(("public", "user_roles"))
            .and_where(Expr::col("user_id").equals(("p", "id")))
            .and_where(Expr::col("role").eq("participant"))
            .take(),
    );
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("private", "evaluation_courses"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            LeftJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "organisation_id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("m", "user_id")).equals(("p", "id"))),
        )
        .and_where(
            Expr::col(("r", "manager"))
                .or(Expr::col(("r", "teacher")))
                .or(Expr::col(("r", "client")))
                .or(Expr::col(("p", "id")).eq(uid())),
        )
        .and_where(
            Expr::col(("m", "user_id"))
                .is_null()
                .or(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(participant)
        .take()
}
pub(super) fn evaluation_classes() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([("c", "id"), ("c", "name")])
        .from_as(("private", "evaluation_courses"), "r")
        .join_as(
            InnerJoin,
            ("private", "course_class_assignments"),
            "a",
            Expr::col(("a", "course_id"))
                .equals(("r", "id"))
                .and(Expr::col(("a", "organisation_id")).equals(("r", "organisation_id"))),
        )
        .join_as(
            InnerJoin,
            ("private", "course_classes"),
            "c",
            Expr::col(("c", "id"))
                .equals(("a", "class_id"))
                .and(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id"))),
        )
        .take()
}
pub(super) fn evaluation_ratings() -> SelectStatement {
    let subject = Expr::col(("e", "subject_kind"));
    let manager = Expr::col(("r", "manager"));
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "run_id"),
            ("e", "rater_role"),
            ("e", "subject_kind"),
            ("e", "subject_id"),
            ("e", "score"),
        ])
        .expr_as(Expr::col(("e", "user_id")).eq(uid()), "mine")
        .columns([("e", "version"), ("e", "comment"), ("p", "display_name")])
        .expr_as(Expr::col(("o", "name")), "company")
        .expr_as(Expr::col(("c", "name")), "class")
        .from_as(("private", "course_evaluations"), "e")
        .join_as(
            InnerJoin,
            ("private", "evaluation_courses"),
            "r",
            Expr::col(("r", "id")).equals(("e", "run_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "profiles"),
            "p",
            manager
                .clone()
                .and(subject.clone().is_in(["lecturer", "participant"]))
                .and(Expr::col(("p", "id")).equals(("e", "subject_id"))),
        )
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            manager
                .clone()
                .and(subject.clone().eq("company"))
                .and(Expr::col(("o", "id")).equals(("e", "subject_id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_classes"),
            "c",
            manager
                .and(subject.eq("class"))
                .and(Expr::col(("c", "id")).equals(("e", "subject_id"))),
        )
        .take()
}
