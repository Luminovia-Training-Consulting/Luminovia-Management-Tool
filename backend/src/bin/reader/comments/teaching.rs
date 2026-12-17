use super::{EXAM, OUTLINE, col};
use crate::{
    commands::{path, setting, setting_uuid},
    reader_scope::{grant, lecturer},
};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin},
    Query, SelectStatement,
};

pub(super) fn run() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("r", "time_zone")])
        .expr_as(col("a", "id"), "actor_id")
        .expr_as(grant("courses.manage"), "manager")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            col("r", "id").eq(setting_uuid("luminovia.comment_teaching_run")),
        )
        .and_where(col("a", "operational"))
        .and_where(col("i", "edition").eq("internal"))
        .and_where(col("r", "archived_at").is_null())
        .and_where(
            path()
                .eq(OUTLINE)
                .or(path().eq(EXAM).and(col("i", "enabled"))),
        )
        .take()
}
fn teacher() -> Expr {
    let roles = || {
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .and_where(col("u", "user_id").equals(("p", "id")))
            .take()
    };
    let admin = roles().and_where(col("u", "role").eq("admin")).take();
    let jobs = roles()
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "rp",
            col("rp", "role").equals(("u", "role")),
        )
        .and_where(col("rp", "permission").eq("jobs.manage"))
        .take();
    lecturer(("p", "id")).or(Expr::exists(admin).and(Expr::exists(jobs)))
}
fn outline() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_teaching_outlines"), "o")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                col("v", "id")
                    .equals(("o", "version_id"))
                    .and(col("v", "uploaded_by").equals(("o", "lecturer_id"))),
            )
            .and_where(col("o", "course_run_id").equals(("r", "id")))
            .and_where(col("o", "lecturer_id").equals(("p", "id")))
            .and_where(
                col("o", "version_id").eq(setting_uuid("luminovia.comment_teaching_version")),
            )
            .take(),
    )
}
pub(super) fn candidates() -> SelectStatement {
    Query::select()
        .column(("r", "id"))
        .expr_as(col("p", "id"), "lecturer_id")
        .expr_as(col("s", "id"), "slot_id")
        .columns([("s", "starts_at"), ("s", "ends_at"), ("r", "time_zone")])
        .from_as(("private", "comment_teaching_run"), "r")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            col("j", "course_run_id")
                .equals(("r", "id"))
                .and(col("j", "status").ne("archived")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "job_id")
                .equals(("j", "id"))
                .and(col("c", "status").eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id")
                .equals(("c", "lecturer_id"))
                .and(col("p", "active")),
        )
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            col("s", "claim_id")
                .equals(("c", "id"))
                .and(col("s", "released_at").is_null()),
        )
        .and_where(
            col("p", "id")
                .equals(("r", "actor_id"))
                .or(col("r", "manager").and(path().eq(OUTLINE))),
        )
        .and_where(teacher())
        .and_where(col("s", "starts_at").lt(col("s", "ends_at")))
        .and_where(path().eq(EXAM).or(outline()))
        .take()
}

// Recheck the exact slot and zone that Rust authorised.
pub(super) fn staff() -> SelectStatement {
    let instant =
        |key| Expr::from(Func::cust("NULLIF").arg(setting(key)).arg("")).cast_as("timestamptz");
    Query::select()
        .columns(["id", "lecturer_id"])
        .from(("private", "comment_teaching_candidates"))
        .and_where(Expr::col("slot_id").eq(setting_uuid("luminovia.comment_slot_id")))
        .and_where(Expr::col("lecturer_id").eq(setting_uuid("luminovia.comment_teacher")))
        .and_where(Expr::col("starts_at").eq(instant("luminovia.comment_start")))
        .and_where(Expr::col("ends_at").eq(instant("luminovia.comment_end")))
        .and_where(Expr::col("time_zone").eq(setting("luminovia.comment_zone")))
        .take()
}
pub(super) fn comment_teaching_outline() -> sea_query::SelectStatement {
    use crate::commands::{path, setting_uuid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, extension::postgres::PgBinOper};

    Query::select()
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .columns([("v", "mime_type"), ("v", "size_bytes"), ("v", "sha256")])
        .from_as(("private", "comment_teaching_staff"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_teaching_outlines"),
            "o",
            Expr::col(("o", "course_run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("o", "lecturer_id")).equals(("s", "lecturer_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("o", "version_id"))
                .and(Expr::col(("v", "uploaded_by")).equals(("o", "lecturer_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(path().eq(OUTLINE))
        .and_where(Expr::col(("v", "id")).eq(setting_uuid("luminovia.comment_teaching_version")))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "owner_id")).equals(("o", "lecturer_id")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("o", "lecturer_id")))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and_where(crate::file_receipts::unfenced())
        .and_where(crate::file_receipts::outside_support_and_billing())
        .take()
}
