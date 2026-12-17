use crate::commands::{path, uid};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

fn c(name: &'static str) -> Expr {
    Expr::col(("c", name))
}

fn detail_rows(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .from_as(("private", table), alias)
        .join_as(
            InnerJoin,
            ("private", "reader_ws_detail"),
            "c",
            Expr::col((alias, "run_id")).eq(c("id")),
        )
        .and_where(c("premium"))
        .take()
}

pub(super) fn ws_roster() -> SelectStatement {
    let participant = Expr::exists(
        Query::select()
            .expr(1)
            .from(("public", "user_roles"))
            .and_where(Expr::col("user_id").equals(("p", "id")))
            .and_where(Expr::col("role").eq("participant"))
            .take(),
    );
    let member = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_participant_memberships"), "m")
            .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("m", "organisation_id")).eq(c("organisation_id")))
            .and_where(Expr::col(("m", "status")).eq("active"))
            .take(),
    );
    Query::select()
        .column(("e", "user_id"))
        .expr_as(Expr::col(("p", "display_name")), "name")
        .column(("e", "status"))
        .expr_as(Expr::col(("cr", "id")), "completion_id")
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .eq(c("id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "user_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_completion_records"),
            "cr",
            Expr::col(("cr", "run_id"))
                .eq(c("id"))
                .and(Expr::col(("cr", "user_id")).equals(("e", "user_id")))
                .and(Expr::col(("cr", "revoked_at")).is_null()),
        )
        .and_where(c("premium"))
        .and_where(c("staff").or(c("client")))
        .and_where(c("manager").or(Expr::col(("p", "active")).and(participant).and(member)))
        .take()
}

pub(super) fn ws_register() -> SelectStatement {
    Query::select()
        .column(("a", "user_id"))
        .expr_as(Expr::col(("s", "id")), "session_id")
        .columns([("a", "state"), ("a", "minutes"), ("a", "version")])
        .from_as(("private", "ws_session_facts"), "s")
        .join_as(
            InnerJoin,
            ("private", "course_attendance"),
            "a",
            Expr::col(("a", "session_id")).equals(("s", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "ws_roster"),
            "r",
            Expr::col(("r", "user_id")).equals(("a", "user_id")),
        )
        .take()
}

pub(super) fn ws_audit() -> SelectStatement {
    let staff = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_ws_detail"))
            .and_where(Expr::col("premium"))
            .and_where(Expr::col("staff"))
            .take(),
    );
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "user_id"),
            ("a", "session_id"),
            ("a", "reason"),
            ("a", "old_state"),
            ("a", "new_state"),
            ("a", "created_at"),
        ])
        .from_as(("private", "course_attendance_audit"), "a")
        .join_as(
            InnerJoin,
            ("private", "ws_session_facts"),
            "s",
            Expr::col(("s", "id")).equals(("a", "session_id")),
        )
        .and_where(staff)
        .take()
}

pub(super) fn ws_preparation() -> SelectStatement {
    detail_rows("course_preparation_items", "i")
        .columns([
            ("i", "id"),
            ("i", "label"),
            ("i", "done"),
            ("i", "client_visible"),
            ("i", "version"),
        ])
        .and_where(c("staff").or(c("client").and(Expr::col(("i", "client_visible")))))
        .take()
}

pub(super) fn ws_questions() -> SelectStatement {
    detail_rows("course_questions", "q")
        .columns([
            ("q", "id"),
            ("q", "body"),
            ("q", "answer"),
            ("q", "version"),
        ])
        .expr_as(Expr::col(("q", "author_id")).eq(uid()), "mine")
        .column(("q", "created_at"))
        .and_where(c("staff").or(c("learner")))
        .take()
}

pub(super) fn ws_notebook() -> SelectStatement {
    detail_rows("course_notebooks", "n")
        .columns([("n", "body"), ("n", "version")])
        .and_where(Expr::col(("n", "user_id")).eq(uid()))
        .take()
}

pub(super) fn ws_feedback() -> SelectStatement {
    detail_rows("course_feedback", "f")
        .columns([("f", "rating"), ("f", "comment"), ("f", "version")])
        .and_where(Expr::col(("f", "user_id")).eq(uid()))
        .take()
}

pub(super) fn ws_feedback_facts() -> SelectStatement {
    let sufficient = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_feedback"), "x")
            .and_where(Expr::col(("x", "run_id")).eq(c("id")))
            .offset(2)
            .limit(1)
            .take(),
    );
    let responses = Query::select()
        .columns([("f", "rating"), ("f", "comment")])
        .and_where(sufficient)
        .take();
    detail_rows("course_feedback", "f")
        .columns([("visible", "rating"), ("visible", "comment")])
        .join_lateral(LeftJoin, responses, "visible", Expr::val(true))
        .and_where(c("staff").or(c("client")))
        .and_where(path().eq("/rpc/course_workspace"))
        .take()
}

pub(super) fn ws_completion() -> SelectStatement {
    detail_rows("course_completion_records", "x")
        .columns([("x", "id"), ("x", "created_at")])
        .and_where(Expr::col(("x", "user_id")).eq(uid()))
        .and_where(Expr::col(("x", "revoked_at")).is_null())
        .take()
}

pub(super) fn ws_repeat_candidates() -> SelectStatement {
    Query::select()
        .columns([("x", "id"), ("x", "created_at")])
        .expr_as(
            Expr::col(("x", "payload")).binary(PgBinOper::GetJsonField, "sessions"),
            "sessions",
        )
        .from_as(("private", "client_course_requests"), "x")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("x", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "reader_ws_detail"),
            "c",
            Expr::col(("j", "course_run_id"))
                .eq(c("id"))
                .and(c("organisation_id").equals(("x", "organisation_id"))),
        )
        .and_where(c("premium"))
        .and_where(c("internal"))
        .and_where(c("client"))
        .take()
}

#[test]
fn feedback_rows_keep_the_privacy_floor() {
    let sql = ws_feedback_facts().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("LEFT JOIN LATERAL"));
    assert!(sql.contains("LIMIT 1 OFFSET 2"));
}
