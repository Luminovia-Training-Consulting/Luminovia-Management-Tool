use crate::{commands::uid, reader_scope::teaching_role};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn class_claims() -> SelectStatement {
    let fenced = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_fenced_runs"), "f")
        .and_where(Expr::col(("f", "id")).equals(("r", "id")))
        .take();
    let deletion = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_operations"), "op")
        .and_where(Expr::col(("op", "target_id")).equals(("j", "id")))
        .and_where(Expr::col(("op", "kind")).eq("job"))
        .take();
    let internal = Query::select()
        .expr(Expr::col("edition").eq("internal"))
        .from(("private", "reader_installation"))
        .take();
    Query::select()
        .columns([("c", "id"), ("c", "job_id")])
        .expr_as(Expr::col(("j", "course_run_id")), "course_id")
        .columns([("d", "class_id"), ("d", "organisation_id")])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_unblocked_jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("j", "course_run_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "job_dispatch"),
            "d",
            Expr::col(("d", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("d", "organisation_id")).equals(("r", "organisation_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("d", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_classes"),
            "cl",
            Expr::col(("cl", "id"))
                .equals(("d", "class_id"))
                .and(Expr::col(("cl", "organisation_id")).equals(("o", "id"))),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
        .and_where(Expr::from(internal))
        .and_where(teaching_role())
        .and_where(Expr::not(Expr::exists(fenced)))
        .and_where(Expr::not(Expr::exists(deletion)))
        .take()
}
pub(super) fn class_slots() -> SelectStatement {
    Query::select()
        .columns([("s", "claim_id"), ("s", "ends_at")])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "class_claims"),
            "a",
            Expr::col(("a", "id")).equals(("s", "claim_id")),
        )
        .take()
}
pub(super) fn class_scope() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("c", "organisation_id")])
        .expr_as(Expr::col(("d", "id")).is_not_null(), "company")
        .from_as(("private", "course_classes"), "c")
        .join_as(
            JoinType::LeftJoin,
            ("private", "class_directory"),
            "d",
            Expr::col(("d", "id")).equals(("c", "organisation_id")),
        )
        .and_where(
            Expr::col(("d", "id")).is_not_null().or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "class_claims"), "a")
                    .and_where(Expr::col(("a", "class_id")).equals(("c", "id")))
                    .take(),
            )),
        )
        .take()
}
pub(super) fn class_ratings() -> SelectStatement {
    let premium = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "profile_premium"), "p")
        .and_where(Expr::col(("p", "id")).equals(("c", "organisation_id")))
        .take();
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "score"),
            ("e", "comment"),
            ("e", "run_id"),
        ])
        .expr_as(Expr::col(("e", "subject_id")), "class_id")
        .column(("e", "version"))
        .expr_as(Expr::col(("e", "user_id")).eq(uid()), "mine")
        .column(("e", "available_via_dispatch"))
        .expr_as(Expr::exists(premium.clone()), "premium")
        .from_as(("private", "course_evaluations"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "class_scope"),
            "c",
            Expr::col(("c", "id")).equals(("e", "subject_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("e", "run_id"))
                .and(Expr::col(("r", "organisation_id")).equals(("c", "organisation_id")))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("e", "subject_kind")).eq("class"))
        .and_where(Expr::col(("e", "rater_role")).eq("lecturer"))
        .and_where(
            Expr::col(("e", "available_via_dispatch"))
                .eq(true)
                .or(Expr::col(("e", "user_id")).eq(uid()))
                .or(Expr::exists(premium)),
        )
        .take()
}
pub(super) fn class_comments() -> SelectStatement {
    Query::select()
        .columns([("n", "id"), ("n", "class_id"), ("n", "comment")])
        .from_as(("private", "company_class_notes"), "n")
        .join_as(
            JoinType::InnerJoin,
            ("private", "class_scope"),
            "c",
            Expr::col(("c", "id"))
                .equals(("n", "class_id"))
                .and(Expr::col(("c", "organisation_id")).equals(("n", "organisation_id"))),
        )
        .take()
}
