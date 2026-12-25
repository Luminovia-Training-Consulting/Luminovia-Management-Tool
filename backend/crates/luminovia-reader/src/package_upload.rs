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
mod download {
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
}
mod write {
    use super::{ACCESS, ASSIGNMENT, EXAM, H5P, SCORM, SUBMISSIONS, col};
    use crate::commands::{Commands, Definition, filtered_member, member, path, uid};
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};
    use std::io::{self, Write};

    fn selected(kind: &'static str, route: Expr) -> Expr {
        Expr::tuple(["run_id", "version_id"].map(Expr::col))
            .in_subquery(
                Query::select()
                    .columns(["id", "version_id"])
                    .from(("private", "upload_scope"))
                    .and_where(route)
                    .take(),
            )
            .and(filtered_member(
                "version_id",
                "upload_own",
                "id",
                Expr::col("kind").eq(kind),
            ))
    }
    fn submission() -> Expr {
        let published = Expr::tuple(["assignment_id", "assignment_version"].map(Expr::col))
            .in_subquery(
                Query::select()
                    .columns(["id", "published_version"])
                    .from(("private", "coursework_definitions"))
                    .take(),
            );
        selected(
            "participant_submission",
            Expr::col("route").is_in(SUBMISSIONS),
        )
        .and(Expr::col("is_exam").eq(path().eq(EXAM)))
        .and(
            Expr::col("assignment_id")
                .is_not_null()
                .eq(path().eq(ASSIGNMENT)),
        )
        .and(Expr::col("assignment_id").is_null().or(published))
    }

    pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let reserve = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "upload_scope"))
                .and_where(Expr::col("route").like("/rpc/reserve%"))
                .take(),
        );
        let company = member("organisation_id", "upload_scope", "organisation_id");
        let user = Expr::col("user_id").eq(uid());
        let actor = Expr::col("id").eq(uid());
        let locks: [Definition<Expr>; 11] = [
            (
                "installation",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton"),
                "select,update(singleton)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                member("id", "upload_scope", "id").and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                member("id", "upload_scope", "organisation_id")
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                Expr::col("enabled"),
                "select,update(enabled)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                company
                    .clone()
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "account",
                "id,email_confirmed_at",
                "auth.users",
                actor.clone(),
                "select,update(id)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                actor.and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "user_id,role",
                "public.user_roles",
                user.clone(),
                "select,update(user_id)",
            ),
            (
                "client",
                "user_id",
                "public.client_organisation_memberships",
                user.clone()
                    .and(Expr::col("removed_at").is_null())
                    .and(company.clone()),
                "select,update(user_id)",
            ),
            (
                "members",
                "user_id",
                "private.company_participant_memberships",
                user.clone()
                    .and(Expr::col("status").eq("active"))
                    .and(company),
                "select,update(user_id)",
            ),
            (
                "enrolled",
                "user_id",
                "public.course_enrolments",
                user.and(Expr::col("status").eq("enrolled")).and(member(
                    "course_run_id",
                    "upload_scope",
                    "id",
                )),
                "select,update(user_id)",
            ),
        ];
        c.install_built("upload_lock_", reserve, &locks)?;
        let fresh = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "upload_scope"), "s")
                .join_as(
                    InnerJoin,
                    ("private", "upload_own"),
                    "v",
                    col("v", "id")
                        .equals(("s", "version_id"))
                        .and(col("v", "client_id").equals(("s", "client_id")))
                        .and(col("v", "live"))
                        .and(col("v", "version").eq(1)),
                )
                .take(),
        );
        c.install_built(
            "upload_new_",
            fresh,
            &[
                (
                    "h5p",
                    "version_id,run_id,expected_sha256",
                    "private.course_h5p_packages",
                    selected("h5p_package", Expr::col("route").eq(H5P)),
                    "insert",
                ),
                (
                    "scorm",
                    "version_id,run_id,expected_sha256",
                    "private.course_scorm_packages",
                    selected("scorm_package", Expr::col("route").eq(SCORM)),
                    "insert",
                ),
                (
                    "submission",
                    "version_id,run_id,expected_sha256,is_exam,assignment_id,assignment_version",
                    "private.course_submissions",
                    submission(),
                    "insert",
                ),
            ],
        )?;
        let audit = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").eq("course_submissions.review_accessed"))
            .and(filtered_member(
                "resource_id",
                "upload_download",
                "version_id",
                Expr::col("review"),
            ));
        c.install_built(
            "upload_review_",
            path().eq(ACCESS),
            &[(
                "audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                audit,
                "insert",
            )],
        )
    }
}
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
