use crate::commands::{Commands, filtered_member, uid};
use sea_query::{Expr, ExprTrait, Query};

fn has_scope(relation: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", relation))
            .take(),
    )
}

fn key(relation: &'static str, field: &'static str) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(field)
                .from(("private", relation))
                .take()
                .into(),
        ),
    )
}

fn evidence(outer: [&'static str; 2], inner: [&'static str; 2], scope: Expr) -> Expr {
    Expr::tuple(outer.map(Expr::col)).in_subquery(
        Query::select()
            .columns(inner)
            .from(("private", "filing_evidence"))
            .and_where(scope)
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let outline = || key("filing_outline", "run_id");
    c.install_built("filing_", has_scope("filing_outline"), &[
        ("outline_run", "id", "public.course_runs", Expr::col("id").eq(outline()).and(Expr::col("archived_at").is_null()), "select,update(id)"),
        ("outlines", "course_run_id,lecturer_id,version_id,revision,updated_at", "private.course_teaching_outlines", Expr::col("course_run_id").eq(outline()).and(Expr::col("lecturer_id").eq(uid())), "select,insert(course_run_id,lecturer_id,version_id,revision),update(version_id,revision,updated_at)"),
    ])?;

    let org = || key("filing_course", "organisation_id");
    let session = Expr::tuple([Expr::col("id"), Expr::col("course_run_id")]).in_subquery(
        Query::select()
            .columns(["session_key", "id"])
            .from(("private", "filing_course"))
            .take(),
    );
    c.install_built(
        "filing_",
        has_scope("filing_course"),
        &[
            (
                "identity",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(singleton)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(role)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                Expr::col("id")
                    .eq(key("filing_course", "id"))
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "platform",
                "singleton",
                "private.platform_lms_settings",
                Expr::col("singleton").and(Expr::col("enabled")),
                "select,update(singleton)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id")
                    .eq(org())
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                Expr::col("organisation_id")
                    .eq(org())
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "clients",
                "organisation_id",
                "public.client_organisation_memberships",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("organisation_id").eq(org())),
                "select,update(organisation_id)",
            ),
            (
                "session",
                "id",
                "public.course_sessions",
                session,
                "select,update(id)",
            ),
        ],
    )?;

    let internal = || Expr::col("internal");
    let session_version = |scope| {
        evidence(
            ["session_id", "version_id"],
            ["session_id", "version_id"],
            scope,
        )
    };
    let where_actor = || Expr::col("attached_by").eq(uid());
    c.install_built(
        "filing_",
        has_scope("filing_evidence"),
        &[
            (
                "resources",
                "id,run_id,version_id,audience,category,created_by,removed_at",
                "private.course_resources",
                Expr::col("audience").eq("client").and(evidence(
                    ["run_id", "version_id"],
                    ["run_id", "version_id"],
                    internal(),
                )),
                "select,insert(run_id,version_id,audience,category,created_by),update(removed_at)",
            ),
            (
                "attachments",
                "id,session_id,resource_id,version_id,attached_by,source",
                "private.course_attendance_evidence",
                session_version(
                    internal()
                        .or(Expr::col(("course_attendance_evidence", "source")).eq("academy_scan")),
                ),
                "select",
            ),
            (
                "attach_internal",
                "id,session_id,resource_id,version_id,attached_by",
                "private.course_attendance_evidence",
                where_actor()
                    .and(session_version(internal()))
                    .and(filtered_member(
                        "resource_id",
                        "filing_resources",
                        "id",
                        Expr::col("removed_at").is_null(),
                    )),
                "select,insert(session_id,resource_id,version_id,attached_by)",
            ),
            (
                "attach_scan",
                "id,session_id,version_id,attached_by,source",
                "private.course_attendance_evidence",
                where_actor()
                    .and(Expr::col("source").eq("academy_scan"))
                    .and(session_version(internal().not())),
                "select,insert(session_id,version_id,attached_by,source)",
            ),
        ],
    )
}
