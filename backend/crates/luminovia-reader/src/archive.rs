//! Scope locks and writes to the reviewed set of at most 50 courses.
use super::commands::{Commands, Definition, member, path, selected_uuid, uid};
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let gate = path()
        .is_in(["/rpc/archive_course_runs", "/rpc/set_course_visibility"])
        .and(grant("courses.manage"));
    let definitions: [Definition<Expr>; 5] = [
        (
            "offers",
            "id,course_run_id,status",
            "public.jobs",
            selected_uuid(Expr::col("course_run_id"), "luminovia.archive_ids"),
            "select,update(id)",
        ),
        (
            "runs",
            "id,organisation_id,published,archived_at",
            "public.course_runs",
            selected_uuid(Expr::col("id"), "luminovia.archive_ids"),
            "select,update(published,archived_at)",
        ),
        (
            "company",
            "id",
            "public.organisations",
            Expr::col("archived_at").is_null().and(member(
                "id",
                "archive_write_runs",
                "organisation_id",
            )),
            "select,update(id)",
        ),
        (
            "slots",
            "course_run_id",
            "public.course_sessions",
            member("course_run_id", "archive_write_runs", "id"),
            "select",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("action").eq("course.visibility.changed"))
                .and(member("resource_id", "archive_write_runs", "id")),
            "insert",
        ),
    ];
    c.install_built("archive_write_", gate, &definitions)
}

#[test]
fn archive_writer_is_path_grant_and_selection_scoped() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("archive_test"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("archive_course_runs"));
    assert!(sql.contains("courses.manage"));
    assert!(sql.contains("ANY"));
    assert!(sql.contains("luminovia.archive_ids"));
    assert!(
        sql.contains("grant select,update(published,archived_at) on private.archive_write_runs")
    );
}
