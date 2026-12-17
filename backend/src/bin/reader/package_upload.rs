//! Package reservations use standard LMS access. Learner submissions use
//! premium course access and require current enrolment for uploads.
use super::{
    Projection,
    commands::{path, setting_uuid, uid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};
#[path = "package_upload/download.rs"]
mod download;
#[path = "package_upload/write.rs"]
mod write;
pub(super) use write::commands;

const H5P: &str = "/rpc/reserve_course_h5p_package";
const SCORM: &str = "/rpc/reserve_course_scorm_package";
const H5P_STATUS: &str = "/rpc/course_h5p_upload_status";
const SCORM_STATUS: &str = "/rpc/course_scorm_upload_status";
const EXAM: &str = "/rpc/reserve_course_exam_submission";
const ASSIGNMENT: &str = "/rpc/reserve_course_assignment_submission";
const SUBMISSIONS: [&str; 3] = ["/rpc/reserve_course_submission", EXAM, ASSIGNMENT];
const STATUS: &str = "/rpc/course_submission_status";
const ACCESS: &str = "/rpc/course_submission_access";
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("upload_scope", scope()),
    built_view!("upload_own", own()),
    built_view!("upload_packages", packages()),
    built_view!("upload_package_metadata", metadata()),
    built_view!("upload_retry", retry()),
    built_view!("upload_submission_status", status()),
    built_view!("upload_exam_submitted", exam()),
    built_view!("upload_download", download::query()),
];

fn col(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn scope() -> SelectStatement {
    let staff = col("c", "staff").and(path().is_in([H5P, SCORM, H5P_STATUS, SCORM_STATUS]));
    let learner = col("c", "premium")
        .and(col("c", "learner"))
        .and(path().is_in(SUBMISSIONS.into_iter().chain([STATUS])))
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "coursework_actor"))
                .and_where(Expr::col("id").equals(("c", "id")))
                .and_where(Expr::col("status").eq("enrolled"))
                .take(),
        ));
    Query::select()
        .columns([("c", "id"), ("c", "organisation_id")])
        .expr_as(col("c", "edition").eq("internal"), "internal")
        .expr_as(path(), "route")
        .expr_as(setting_uuid("luminovia.upload_version"), "version_id")
        .expr_as(setting_uuid("luminovia.upload_client"), "client_id")
        .columns([("c", "staff"), ("c", "learner"), ("c", "premium")])
        .from_as(("private", "materials_course"), "c")
        .and_where(col("c", "writable"))
        .and_where(staff.or(learner))
        .take()
}
fn unfenced() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "learning_file_fences"))
            .and_where(Expr::col("id").equals(("d", "id")))
            .take(),
    )
    .not()
}
fn own() -> SelectStatement {
    let live = col("d", "owner_id")
        .eq(uid())
        .and(col("d", "current_version_id").equals(("v", "id")))
        .and(col("d", "deleted_at").is_null())
        .and(unfenced());
    Query::select()
        .columns(
            [
                "id",
                "document_id",
                "client_id",
                "version",
                "original_name",
                "mime_type",
                "size_bytes",
                "object_path",
                "status",
                "sha256",
            ]
            .map(|f| ("v", f)),
        )
        .expr_as(live, "live")
        .column(("d", "kind"))
        .from_as(("private", "upload_scope"), "s")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "uploaded_by").eq(uid()).and(
                col("v", "client_id")
                    .equals(("s", "client_id"))
                    .or(col("v", "id").equals(("s", "version_id"))),
            ),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "id").equals(("v", "document_id")),
        )
        .take()
}
fn packages() -> SelectStatement {
    let branch = |table: &'static str, kind: &'static str, routes: [&'static str; 2]| {
        Query::select()
            .columns(["version_id", "run_id", "expected_sha256", "withdrawn_at"].map(|f| ("x", f)))
            .from_as(("private", "upload_scope"), "s")
            .join_as(
                InnerJoin,
                ("private", table),
                "x",
                col("x", "version_id").equals(("s", "version_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "upload_own"),
                "v",
                col("v", "id")
                    .equals(("x", "version_id"))
                    .and(col("v", "live"))
                    .and(col("v", "kind").eq(kind)),
            )
            .and_where(col("s", "route").is_in(routes))
            .take()
    };
    branch("course_h5p_packages", "h5p_package", [H5P, H5P_STATUS])
        .union(
            UnionType::All,
            branch(
                "course_scorm_packages",
                "scorm_package",
                [SCORM, SCORM_STATUS],
            ),
        )
        .take()
}
fn document() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "owner_id",
                "uploaded_by",
                "scope",
                "kind",
                "room_id",
                "job_id",
                "original_name",
                "mime_type",
                "size_bytes",
                "status",
            ]
            .map(|f| ("d", f)),
        )
        .take()
}
fn timestamps(q: &mut SelectStatement) -> &mut SelectStatement {
    q.columns(["current_version_id", "created_at", "deleted_at"].map(|f| ("d", f)))
}
fn metadata() -> SelectStatement {
    timestamps(document().column(("d", "client_id")))
        .columns([("d", "message_only"), ("x", "expected_sha256")])
        .from_as(("private", "upload_packages"), "x")
        .join_as(
            InnerJoin,
            ("private", "upload_scope"),
            "s",
            col("s", "id")
                .equals(("x", "run_id"))
                .and(col("s", "route").is_in([H5P_STATUS, SCORM_STATUS])),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "current_version_id")
                .equals(("x", "version_id"))
                .and(col("d", "owner_id").eq(uid())),
        )
        .and_where(col("x", "withdrawn_at").is_null())
        .take()
}
fn live_submission() -> Expr {
    col("v", "live")
        .and(col("v", "version").eq(1))
        .and(col("v", "kind").eq("participant_submission"))
}
fn submission() -> Expr {
    col("x", "version_id")
        .equals(("v", "id"))
        .and(col("x", "run_id").equals(("s", "id")))
        .and(col("x", "withdrawn_at").is_null())
}
fn retry() -> SelectStatement {
    // Keep the reservation visible even if the submission has been withdrawn.
    Query::select()
        .columns(
            [
                "id",
                "document_id",
                "original_name",
                "mime_type",
                "size_bytes",
                "object_path",
                "status",
            ]
            .map(|f| ("v", f)),
        )
        .columns(
            [
                "expected_sha256",
                "assignment_id",
                "assignment_version",
                "is_exam",
            ]
            .map(|f| ("x", f)),
        )
        .from_as(("private", "upload_scope"), "s")
        .join_as(
            InnerJoin,
            ("private", "upload_own"),
            "v",
            col("v", "client_id").equals(("s", "client_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_submissions"),
            "x",
            submission().and(live_submission()),
        )
        .and_where(col("s", "route").is_in(SUBMISSIONS))
        .take()
}
fn status() -> SelectStatement {
    timestamps(&mut document())
        .columns([("x", "assignment_id"), ("x", "is_exam"), ("v", "sha256")])
        .from_as(("private", "upload_scope"), "s")
        .join_as(
            InnerJoin,
            ("private", "upload_own"),
            "v",
            col("v", "id")
                .equals(("s", "version_id"))
                .and(live_submission()),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "id").equals(("v", "document_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "course_submissions"),
            "x",
            submission(),
        )
        .and_where(col("s", "route").eq(STATUS))
        .take()
}
fn exam() -> SelectStatement {
    Query::select()
        .column(("e", "run_id"))
        .from_as(("private", "upload_scope"), "s")
        .join_as(
            InnerJoin,
            ("private", "course_exam_results"),
            "e",
            col("e", "run_id")
                .equals(("s", "id"))
                .and(col("e", "participant_id").eq(uid()))
                .and(col("e", "submitted_at").is_not_null()),
        )
        .and_where(col("s", "route").eq(EXAM))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn download_checks_attempt_exam_and_storage_fences_independently() {
        let sql = download::query().to_string(PostgresQueryBuilder);
        for guard in [
            "course_assignment_attempts",
            "course_assignment_team_members",
            "submitted_version_id",
            "learning_file_fences",
            "coursework_roster",
            "expected_sha256",
            "object_path",
            "luminovia.upload_version",
            ACCESS,
        ] {
            assert!(sql.contains(guard), "missing {guard}");
        }
        let projection = sql.split_once(" FROM ").unwrap().0;
        for secret in ["object_path", "owner_id", "team_id"] {
            assert!(!projection.contains(secret));
        }
    }

    #[test]
    fn reservation_locks_and_submission_modes_stay_separate() {
        let mut bytes = Vec::new();
        commands(&mut super::super::commands::Commands::new(
            &mut bytes,
            Some("course_writer"),
        ))
        .unwrap();
        let sql = String::from_utf8(bytes).unwrap();
        let rules = sql
            .split_once("create or replace view private.upload_new_submission ")
            .unwrap()
            .1
            .split_once("with local check option")
            .unwrap()
            .0;
        for predicate in [
            EXAM,
            ASSIGNMENT,
            "participant_submission",
            "assignment_version",
            "published_version",
            "coursework_definitions",
        ] {
            assert!(rules.contains(predicate), "missing {predicate}");
        }
        assert!(!rules.contains(H5P) && !rules.contains(SCORM));
        assert!(sql.contains(
            "grant select,update(user_id) on private.upload_lock_enrolled to authenticated;"
        ));
    }
}
