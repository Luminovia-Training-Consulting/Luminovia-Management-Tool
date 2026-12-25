use super::{
    EXTRA, IMPORT, KEYS, PREPARATION, REMOVE, SAVE, SCHEDULE, SHARE, WITHOUT, WRITER, c, col, staff,
};
use crate::commands::{Commands, member, scalar_field, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use std::io::{self, Write};

pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    locks(c)?;
    without(c)?;
    schedule(c)?;
    extra(c)?;
    import(c)?;
    grade(c)?;
    pdf(c)
}
fn field(k: &'static str) -> Expr {
    Expr::col(k)
}
fn actor(k: &'static str) -> Expr {
    field(k).eq(uid())
}
fn scope(k: &'static str) -> Expr {
    scalar_field(WRITER, k)
}
fn run() -> Expr {
    field("run_id").eq(scope("id"))
}
fn roster(k: &'static str) -> Expr {
    member(k, "timed_roster_base", "participant_id")
}
fn permitted(filter: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", WRITER), "c")
            .and_where(filter)
            .take(),
    )
}
fn preparation() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", PREPARATION))
            .take(),
    )
}
fn audit() -> Expr {
    let event = |route: &'static str, action: &'static str| {
        col("k", "route").eq(route).and(field("action").eq(action))
    };
    let save = col("k", "route")
        .is_in([SAVE, IMPORT])
        .and(field("action").eq("course_exam.grades_saved"));
    let course = field("resource_id").equals(("k", "run_key")).and(
        event(WITHOUT, "course.no_exam_confirmed")
            .or(event(SCHEDULE, "course_exam.schedule_saved"))
            .or(event(EXTRA, "course_exam.time_allowance_revised"))
            .or(save)
            .or(event(SAVE, "course_exam.grades_published")),
    );
    let paper = field("resource_id")
        .equals(("k", "paper_key"))
        .and(event(SHARE, "course.exam_pdf_shared").or(event(REMOVE, "course.exam_pdf_removed")));
    actor("actor_id").and(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", KEYS), "k")
            .and_where(course.or(paper))
            .take(),
    ))
}
fn document() -> Expr {
    actor("owner_id").and(
        field("id").in_subquery(
            Query::select()
                .column(("v", "document_id"))
                .from_as(("public", "document_versions"), "v")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", WRITER),
                    "c",
                    c("version_key").equals(("v", "id")),
                )
                .take(),
        ),
    )
}
fn links() -> Expr {
    let paper = |k| col("course_exam_documents", k);
    let share = c("route")
        .eq(SHARE)
        .and(c("version_key").eq(paper("version_id")));
    let remove = c("route")
        .eq(REMOVE)
        .and(c("paper_key").eq(paper("id")))
        .and(c("internal").or(paper("created_by").eq(uid())));
    permitted(c("id").eq(paper("run_id")).and(share.or(remove)))
}
fn locks(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "timed_lock_",
        permitted(Expr::val(true)).or(preparation()),
        &[
            (
                "install",
                "singleton",
                "private.installation_identity",
                field("singleton").and(field("edition").ne("internal")),
                "select,update(singleton)",
            ),
            (
                "platform",
                "singleton",
                "private.platform_lms_settings",
                field("singleton").and(field("enabled")),
                "select,update(singleton)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                field("id")
                    .eq(scope("id"))
                    .and(field("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "org",
                "id",
                "public.organisations",
                field("id")
                    .eq(scope("organisation_id"))
                    .and(field("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                field("organisation_id")
                    .eq(scope("organisation_id"))
                    .and(field("enabled"))
                    .and(field("activation")),
                "select,update(organisation_id)",
            ),
            ("auth", "id", "auth.users", actor("id"), "select,update(id)"),
            (
                "actor",
                "id",
                "public.profiles",
                actor("id").and(field("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "user_id,role",
                "public.user_roles",
                actor("user_id"),
                "select,update(user_id)",
            ),
            (
                "client",
                "user_id",
                "public.client_organisation_memberships",
                actor("user_id").and(field("organisation_id").eq(scope("organisation_id"))),
                "select,update(user_id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit(),
                "insert",
            ),
        ],
    )
}
fn without(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "timed_without_",
        preparation(),
        &[
            (
                "run",
                "id",
                "public.course_runs",
                field("id")
                    .eq(scalar_field(PREPARATION, "id"))
                    .and(field("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "settings",
                "run_id,version,required,without_exam_version,updated_by,updated_at",
                "private.course_exam_settings",
                field("run_id").eq(scalar_field(PREPARATION, "id")),
                concat!(
                    "select,insert(run_id),update(version,",
                    "without_exam_version,updated_by,updated_at)",
                ),
            ),
        ],
    )
}
fn schedule(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "timed_schedule_",
        permitted(super::c("route").eq(SCHEDULE)),
        &[
            (
                "exam",
                "run_id,title,visible_from,starts_at,ends_at,pass_percent,version",
                "private.course_timed_exams",
                run(),
                concat!(
                    "select,insert(run_id,title,visible_from,starts_at,",
                    "ends_at,pass_percent),update(title,visible_from,",
                    "starts_at,ends_at,pass_percent,version)",
                ),
            ),
            (
                "settings",
                "run_id,required,version,updated_by,updated_at,allow_untimed_papers",
                "private.course_exam_settings",
                run(),
                concat!(
                    "select,insert(run_id,required,version,updated_by),",
                    "update(required,version,updated_by,updated_at,",
                    "allow_untimed_papers)",
                ),
            ),
        ],
    )
}
fn extra(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "timed_extra_",
        permitted(super::c("route").eq(EXTRA).and(super::c("manager"))),
        &[
            (
                "enrolment",
                "user_id",
                "public.course_enrolments",
                field("course_run_id")
                    .eq(scope("id"))
                    .and(field("user_id").eq(scope("person")))
                    .and(field("status").eq("enrolled")),
                "select,update(user_id)",
            ),
            (
                "exam",
                "run_id,starts_at,published_at",
                "private.course_timed_exams",
                run().and(Expr::exists(
                    Query::select()
                        .expr(1)
                        .from(("private", "timed_schedule_base"))
                        .and_where(field("required"))
                        .take(),
                )),
                "select,update(run_id)",
            ),
            (
                "allowances",
                "run_id,participant_id,revision,extra_minutes",
                "private.course_exam_time_revisions",
                run().and(field("participant_id").eq(scope("person"))),
                "select,insert",
            ),
        ],
    )
}
fn import(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "timed_import_",
        permitted(super::c("route").eq(IMPORT).and(staff())),
        &[
            (
                "profiles",
                "id",
                "public.profiles",
                roster("id").and(field("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "user_id",
                "public.user_roles",
                roster("user_id").and(field("role").eq("participant")),
                "select,update(user_id)",
            ),
            (
                "members",
                "user_id",
                "private.company_participant_memberships",
                roster("user_id")
                    .and(field("organisation_id").eq(scope("organisation_id")))
                    .and(field("status").eq("active")),
                "select,update(user_id)",
            ),
            (
                "enrolments",
                "user_id",
                "public.course_enrolments",
                field("course_run_id")
                    .eq(scope("id"))
                    .and(field("status").is_in(["enrolled", "completed"])),
                "select,update(user_id)",
            ),
        ],
    )
}
fn grade(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "timed_grade_",
        permitted(super::c("route").is_in([IMPORT, SAVE]).and(staff())),
        &[
            (
                "results",
                "run_id,participant_id,score",
                "private.course_exam_results",
                run().and(roster("participant_id")),
                "select,insert,update(score)",
            ),
            (
                "exam",
                "run_id,version,published_at",
                "private.course_timed_exams",
                run(),
                "select,update(version,published_at)",
            ),
        ],
    )
}
fn pdf(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "timed_pdf_",
        permitted(super::c("route").is_in([SHARE, REMOVE])),
        &[
            (
                "document",
                "id",
                "public.documents",
                document(),
                "select,update(id)",
            ),
            (
                "version",
                "id",
                "public.document_versions",
                field("id").eq(scope("version_key")).and(member(
                    "document_id",
                    "timed_pdf_document",
                    "id",
                )),
                "select,update(id)",
            ),
            (
                "links",
                "id,run_id,version_id,audience,created_by,removed_at",
                "private.course_exam_documents",
                links(),
                concat!(
                    "select,insert(run_id,version_id,audience,",
                    "created_by),update(removed_at)",
                ),
            ),
        ],
    )
}
