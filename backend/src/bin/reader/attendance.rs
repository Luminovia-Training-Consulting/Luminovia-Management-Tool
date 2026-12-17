//! Each operation sees only its current run, assignments and people. Revision
//! and report scopes are separate from the ability to create a new signature.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

fn attendance_evidence() -> SelectStatement {
    let mut internal = Query::select()
        .column(("e", "id"))
        .expr_as(Expr::col(("r", "id")), "resource_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .column(("e", "attached_at"))
        .from_as(("private", "att_session"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance_evidence"),
            "e",
            Expr::col(("e", "session_id")).equals(("t", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_resources"),
            "r",
            Expr::col(("r", "id"))
                .equals(("e", "resource_id"))
                .and(Expr::col(("r", "run_id")).equals(("t", "run_id")))
                .and(Expr::col(("r", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("e", "version_id"))
                .and(Expr::col(("v", "id")).equals(("r", "version_id")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("t", "route")).eq("/rpc/course_session_register"))
        .and_where(Expr::col(("t", "edition")).eq("internal"))
        .and_where(Expr::col(("t", "premium")))
        .take();
    let external = Query::select()
        .column(("e", "id"))
        .expr_as(
            Expr::val(Option::<String>::None).cast_as("uuid"),
            "resource_id",
        )
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .column(("e", "attached_at"))
        .from_as(("private", "att_session"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance_evidence"),
            "e",
            Expr::col(("e", "session_id"))
                .equals(("t", "id"))
                .and(Expr::col(("e", "source")).eq("academy_scan")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_course_material_intake"),
            "x",
            Expr::col(("x", "run_id"))
                .equals(("t", "run_id"))
                .and(Expr::col(("x", "session_id")).equals(("e", "session_id")))
                .and(Expr::col(("x", "version_id")).equals(("e", "version_id")))
                .and(Expr::col(("x", "purpose")).eq("attendance_evidence")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("x", "version_id"))
                .and(Expr::col(("v", "sha256")).equals(("x", "expected_sha256")))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "version")).eq(1)),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("d", "status")).eq("clean"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("t", "route")).eq("/rpc/course_session_register"))
        .and_where(
            Expr::col(("t", "edition"))
                .ne("internal")
                .or(Expr::col(("t", "premium")).not()),
        )
        .and_where(crate::file_receipts::accepted(Expr::col(("t", "edition"))))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("v", "uploaded_by")))
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(crate::outline_dao::storage_fence().not())
        .take();
    internal.union(UnionType::All, external).take()
}
#[path = "attendance/lesson.rs"]
mod lesson;
#[path = "attendance/lock.rs"]
mod lock;
#[path = "attendance/register.rs"]
mod register;
#[path = "attendance/retained.rs"]
mod retained;
#[path = "attendance/scope.rs"]
mod scope;
#[path = "attendance/sign.rs"]
mod sign;
#[path = "attendance/write.rs"]
mod write;
#[path = "attendance/write_sign.rs"]
mod write_sign;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("att_keys", sign::att_keys()),
    built_view!("att_lesson_actor", sign::att_lesson_actor()),
    built_view!("att_lesson_scope_rows", lesson::att_lesson_scope_rows()),
    built_view!("att_lesson_versions", lesson::att_lesson_versions()),
    built_view!("att_sign_scope", lesson::att_sign_scope()),
    built_view!("att_revision_numbers", lesson::att_revision_numbers()),
    built_view!("att_sign_versions", lesson::att_sign_versions()),
    built_view!("att_scope", scope::att_scope()),
    built_view!("att_class", scope::att_class()),
    built_view!("att_runs", scope::att_runs()),
    built_view!("att_members", scope::att_members()),
    built_view!("att_session", register::att_session()),
    built_view!("att_marks", register::att_marks()),
    built_view!("att_audit", register::att_audit()),
    built_view!("att_evidence", attendance_evidence()),
    built_view!("att_completions", retained::att_completions()),
    built_view!("att_retained", retained::att_retained()),
    built_view!("att_retained_marks", retained::att_retained_marks()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    lock::commands(c)?;
    write_sign::commands(c)?;
    retained::commands(c)?;
    write::commands(c)
}

#[test]
fn attendance_rollup_deduplicates_runs_and_signatures_keep_the_time_gate() {
    use sea_query::PostgresQueryBuilder;
    let runs = scope::att_runs().to_string(PostgresQueryBuilder);
    assert!(runs.contains(" UNION ") && !runs.contains(" UNION ALL "));
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("attendance_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let entry = sql
        .split_once("create or replace view private.att_sign_entry ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    assert!(entry.contains(r#""x"."ends_at" <= statement_timestamp()"#));
    assert!(entry.contains(r#""course_lesson_log_versions"."organisation_id""#));
    assert!(entry.contains("IS DISTINCT FROM"));
}
