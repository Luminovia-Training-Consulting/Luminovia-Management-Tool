//! Preserve retired numeric columns on upgrades. Only scoped fact tags
//! reach the Rust counter, never message contents or participant identities.
use super::col;
use crate::commands::path;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};
fn retired() -> Expr {
    Expr::val(None::<i64>).cast_as("bigint")
}
pub(super) fn company() -> SelectStatement {
    let active = Query::select()
        .expr(1)
        .from_as(("private", "company_premium_settings"), "p")
        .and_where(col("p", "organisation_id").equals(("o", "id")))
        .and_where(col("p", "enabled"))
        .and_where(col("p", "activation"))
        .take();
    let enabled = Query::select()
        .expr(1)
        .from(("private", "platform_lms_settings"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("enabled"))
        .take();
    Query::select()
        .column(("o", "id"))
        .expr_as(
            col("o", "archived_at").is_null().and(Expr::exists(active)),
            "premium_enabled",
        )
        .expr_as(retired(), "course_count")
        .from_as(("public", "organisations"), "o")
        .join_as(
            InnerJoin,
            ("private", "organisation_action_actor"),
            "a",
            col("a", "target")
                .equals(("o", "id"))
                .and(col("a", "admin")),
        )
        .and_where(path().eq("/rpc/retained_company_lms"))
        .and_where(Expr::exists(enabled))
        .take()
}
fn runs() -> SelectStatement {
    Query::select()
        .from_as(("private", "organisation_retained_company"), "o")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            col("r", "organisation_id").equals(("o", "id")),
        )
        .take()
}
pub(super) fn courses() -> SelectStatement {
    let mut q = runs();
    q.columns([("r", "id"), ("t", "title"), ("r", "archived_at")]);
    for name in [
        "sessions",
        "enrolments",
        "attendance_entries",
        "course_group_messages",
        "questions",
        "quiz_attempts",
        "completion_records",
    ] {
        q.expr_as(retired(), name);
    }
    q.expr_as(col("t", "id").is_not_null(), "has_template")
        .join_as(
            LeftJoin,
            ("public", "course_templates"),
            "t",
            col("t", "id").equals(("r", "template_id")),
        )
        .take()
}
pub(super) fn facts() -> SelectStatement {
    let tag = |kind: i32, schema: &'static str, table: &'static str, key: &'static str| {
        Query::select()
            .expr_as(kind, "kind")
            .from_as((schema, table), "s")
            .and_where(col("s", key).equals(("r", "id")))
            .take()
    };
    let attendance = tag(2, "public", "course_sessions", "course_run_id")
        .join_as(
            InnerJoin,
            ("private", "course_attendance"),
            "a",
            col("a", "session_id").equals(("s", "id")),
        )
        .take();
    let messages = tag(3, "public", "chat_rooms", "course_run_id")
        .join_as(
            InnerJoin,
            ("public", "messages"),
            "m",
            col("m", "room_id").equals(("s", "id")),
        )
        .and_where(col("s", "kind").eq("participant_course"))
        .and_where(col("m", "deleted_at").is_null())
        .take();
    let mut facts = tag(0, "public", "course_sessions", "course_run_id");
    for query in [
        tag(1, "public", "course_enrolments", "course_run_id"),
        attendance,
        messages,
        tag(4, "private", "course_questions", "run_id"),
        tag(5, "private", "course_quiz_attempts", "run_id"),
        tag(6, "private", "course_completion_records", "run_id"),
    ] {
        facts.union(UnionType::All, query);
    }
    Query::select()
        .expr_as(col("r", "id"), "run_id")
        .column(("f", "kind"))
        .from_as(("private", "organisation_retained_courses"), "r")
        .join_lateral(InnerJoin, facts, "f", Expr::val(true))
        .and_where(col("r", "has_template"))
        .take()
}
pub(super) fn resources() -> SelectStatement {
    runs()
        .column(("f", "run_id"))
        .expr_as(col("v", "original_name"), "name")
        .columns([("v", "version"), ("f", "audience")])
        .expr_as(col("f", "removed_at").is_not_null(), "removed")
        .join_as(
            InnerJoin,
            ("private", "course_resources"),
            "f",
            col("f", "run_id").equals(("r", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "id").equals(("f", "version_id")),
        )
        .take()
}
