use super::{ACCESS, col, unfenced};
use crate::commands::{path, setting_uuid, uid};
use sea_query::{
    Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement, extension::postgres::PgExpr,
};

fn related(table: &'static str, alias: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", table), alias)
            .and_where(predicate)
            .take(),
    )
}
fn assignment(owner: Expr) -> Expr {
    let team = related(
        "course_assignment_team_members",
        "m",
        col("m", "team_id")
            .equals(("a", "team_id"))
            .and(col("m", "assignment_id").equals(("a", "assignment_id")))
            .and(col("m", "user_id").eq(uid())),
    );
    let attempt = related(
        "course_assignment_attempts",
        "a",
        col("a", "file_version_id")
            .equals(("v", "id"))
            .and(col("a", "assignment_id").equals(("x", "assignment_id")))
            .and(col("c", "staff").or(col("c", "learner").and(owner.or(team)))),
    );
    col("x", "assignment_id").is_null().or(attempt)
}
fn exam(owner: Expr) -> Expr {
    let submitted = related(
        "course_exam_results",
        "e",
        col("e", "run_id")
            .equals(("c", "id"))
            .and(col("e", "submitted_version_id").equals(("v", "id"))),
    );
    col("x", "is_exam")
        .not()
        .or(col("c", "staff").or(owner).and(submitted))
}
fn audience(owner: Expr) -> Expr {
    let roster = related(
        "coursework_roster",
        "r",
        col("r", "user_id").equals(("d", "owner_id")),
    );
    col("x", "assignment_id")
        .is_not_null()
        .or(col("x", "is_exam"))
        .or(owner)
        .or(col("c", "manager"))
        .or(col("c", "teacher").or(col("c", "client")).and(roster))
}
pub(super) fn query() -> SelectStatement {
    let owner = col("d", "owner_id").eq(uid());
    let object_path = col("d", "owner_id")
        .cast_as("text")
        .concatenate("/")
        .concatenate(col("d", "id").cast_as("text"))
        .concatenate("/")
        .concatenate(col("v", "id").cast_as("text"));
    Query::select()
        .expr_as(col("v", "id"), "version_id")
        .expr_as(col("v", "original_name"), "name")
        .columns([("v", "mime_type"), ("v", "size_bytes"), ("v", "sha256")])
        .expr_as(col("c", "staff").or(col("c", "client")), "review")
        .from_as(("private", "coursework_scope"), "c")
        .join_as(
            InnerJoin,
            ("private", "course_submissions"),
            "x",
            col("x", "run_id")
                .equals(("c", "id"))
                .and(col("x", "withdrawn_at").is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "id")
                .equals(("x", "version_id"))
                .and(col("v", "version").eq(1))
                .and(col("v", "status").eq("clean"))
                .and(col("v", "sha256").equals(("x", "expected_sha256"))),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "id")
                .equals(("v", "document_id"))
                .and(col("d", "current_version_id").equals(("v", "id")))
                .and(col("d", "status").eq("clean"))
                .and(col("d", "deleted_at").is_null())
                .and(col("v", "object_path").eq(object_path)),
        )
        .and_where(path().eq(ACCESS))
        .and_where(col("v", "id").eq(setting_uuid("luminovia.upload_version")))
        .and_where(unfenced())
        .and_where(assignment(owner.clone()))
        .and_where(exam(owner.clone()))
        .and_where(audience(owner))
        .take()
}
