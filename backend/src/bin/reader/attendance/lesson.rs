//! Scope lesson history separately from the permission to sign a new revision.
//! Rust checks the end instant, and the write boundary rechecks it on insert.
use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement, UnionType};

fn blocked(teacher: (&'static str, &'static str)) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturer_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("b", "lecturer_id")).equals(teacher))
            .and_where(Expr::col(("b", "blocked")))
            .take(),
    )
}
pub(super) fn att_lesson_scope_rows() -> SelectStatement {
    let own = Expr::col(("a", "own")).and(Expr::col(("c", "lecturer_id")).equals(("a", "id")));
    let management = Expr::col(("a", "management"));
    let customer = Expr::col(("a", "customer")).and(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_lms_clients"), "x")
            .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
            .take(),
    ));
    let signable = own
        .clone()
        .and(Expr::col(("c", "status")).eq("confirmed"))
        .and(Expr::col(("s", "released_at")).is_null())
        .and(Expr::col(("r", "archived_at")).is_null())
        .and(blocked(("c", "lecturer_id")).not());
    Query::select()
        .column(("s", "id"))
        .expr_as(Expr::col(("r", "id")), "course_run_id")
        .columns([("r", "organisation_id"), ("j", "title")])
        .expr_as(Expr::col(("p", "display_name")), "lecturer_name")
        .columns([("s", "starts_at"), ("s", "ends_at"), ("j", "time_zone")])
        .expr_as(own.clone(), "own")
        .column(("a", "management"))
        .expr_as(customer.clone(), "customer")
        .expr_as(signable, "signable")
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "att_lesson_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(own.or(management).or(customer))
        .take()
}
const FIELDS: [&str; 8] = [
    "revision",
    "lecturer_name",
    "scheduled_start",
    "scheduled_end",
    "time_zone",
    "topic",
    "description",
    "signed_at",
];

pub(super) fn att_lesson_versions() -> SelectStatement {
    let own = Expr::col(("s", "own")).and(Expr::col(("v", "lecturer_id")).eq(uid()));
    let customer = Expr::col(("s", "customer"))
        .and(Expr::col(("v", "organisation_id")).equals(("s", "organisation_id")));
    Query::select()
        .column(("v", "session_id"))
        .columns(FIELDS.map(|f| ("v", f)))
        .from_as(("private", "att_lesson_scope_rows"), "s")
        .join_as(
            InnerJoin,
            ("private", "course_lesson_log_versions"),
            "v",
            Expr::col(("v", "session_id"))
                .equals(("s", "id"))
                .and(Expr::col(("v", "course_run_id")).equals(("s", "course_run_id"))),
        )
        .and_where(own.or(Expr::col(("s", "management"))).or(customer))
        .take()
}
pub(super) fn att_sign_scope() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "claim_id")])
        .expr_as(Expr::col(("r", "id")), "course_run_id")
        .columns([
            ("r", "organisation_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("j", "time_zone"),
        ])
        .expr_as(blocked(("a", "id")), "blocked")
        .from_as(("private", "att_keys"), "a")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "id"))
                .equals(("a", "session_key"))
                .and(Expr::col(("s", "released_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "claim_id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("j", "course_run_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("a", "edition")).eq("internal"))
        .and_where(Expr::col(("a", "enabled")))
        .and_where(Expr::col(("a", "teacher")))
        .and_where(Expr::col(("a", "route")).eq("/rpc/sign_course_lesson_log"))
        .take()
}
fn revisions(scope: &'static str) -> SelectStatement {
    Query::select()
        .columns([("v", "session_id"), ("v", "revision")])
        .from_as(("private", "course_lesson_log_versions"), "v")
        .join_as(
            InnerJoin,
            ("private", scope),
            "s",
            Expr::col(("s", "id")).equals(("v", "session_id")),
        )
        .take()
}
pub(super) fn att_revision_numbers() -> SelectStatement {
    revisions("att_lesson_scope_rows")
        .and_where(Expr::col(("s", "signable")))
        .union(UnionType::All, revisions("att_sign_scope"))
        .take()
}
pub(super) fn att_sign_versions() -> SelectStatement {
    Query::select()
        .columns([
            ("v", "session_id"),
            ("v", "course_run_id"),
            ("v", "organisation_id"),
        ])
        .columns(FIELDS.map(|f| ("v", f)))
        .column(("v", "request_id"))
        .from_as(("private", "course_lesson_log_versions"), "v")
        .and_where(Expr::col(("v", "lecturer_id")).eq(uid()))
        .and_where(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "att_sign_scope"))
                .take(),
        ))
        .take()
}
