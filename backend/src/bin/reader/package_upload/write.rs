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
            member("id", "upload_scope", "organisation_id").and(Expr::col("archived_at").is_null()),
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
