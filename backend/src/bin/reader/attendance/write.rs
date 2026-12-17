use crate::commands::{Commands, member, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let install = Expr::col("singleton").and(Expr::col("edition").ne("internal"));
    let run = Expr::col("id")
        .eq(scalar_field("att_session", "run_id"))
        .and(Expr::col("archived_at").is_null());
    let org = Expr::col("id")
        .eq(scalar_field("att_session", "organisation_id"))
        .and(Expr::col("archived_at").is_null());
    let client = Expr::col("user_id")
        .eq(uid())
        .and(Expr::col("organisation_id").eq(scalar_field("att_session", "organisation_id")));
    let session = Expr::col("id")
        .eq(scalar_field("att_session", "id"))
        .and(Expr::col("course_run_id").eq(scalar_field("att_session", "run_id")));
    let profile = Expr::col("id")
        .eq(scalar_field("att_session", "user_key"))
        .and(Expr::col("active"));
    let role = Expr::col("user_id")
        .eq(scalar_field("att_session", "user_key"))
        .and(Expr::col("role").eq("participant"));
    let membership = Expr::col("user_id")
        .eq(scalar_field("att_session", "user_key"))
        .and(
            Expr::col("organisation_id")
                .eq(scalar_field("att_session", "organisation_id"))
                .and(Expr::col("status").eq("active")),
        );
    let enrolment = Expr::col("user_id")
        .eq(scalar_field("att_session", "user_key"))
        .and(
            Expr::col("course_run_id")
                .eq(scalar_field("att_session", "run_id"))
                .and(Expr::col("status").is_in(["enrolled", "completed"])),
        );
    let mark = Expr::col("session_id")
        .eq(scalar_field("att_session", "id"))
        .and(
            Expr::col("user_id")
                .eq(scalar_field("att_session", "user_key"))
                .and(member("user_id", "att_members", "user_id")),
        );
    let audit = Expr::col("actor_id").eq(uid()).and(
        Expr::col("session_id")
            .eq(scalar_field("att_session", "id"))
            .and(
                Expr::col("user_id")
                    .eq(scalar_field("att_session", "user_key"))
                    .and(member("user_id", "att_members", "user_id")),
            ),
    );
    let allowed = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "att_session"))
            .and_where(Expr::col("route").is_in([
                "/rpc/save_course_session_attendance",
                "/rpc/import_course_session_attendance",
            ]))
            .take(),
    );
    c.install_built(
        "att_write_",
        allowed,
        &[
            (
                "install",
                "singleton",
                "private.installation_identity",
                install,
                "select,update(singleton)",
            ),
            ("run", "id", "public.course_runs", run, "select,update(id)"),
            (
                "org",
                "id",
                "public.organisations",
                org,
                "select,update(id)",
            ),
            (
                "client",
                "user_id",
                "public.client_organisation_memberships",
                client,
                "select,update(user_id)",
            ),
            (
                "session",
                "id",
                "public.course_sessions",
                session,
                "select,update(id)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                profile,
                "select,update(id)",
            ),
            (
                "role",
                "user_id",
                "public.user_roles",
                role,
                "select,update(user_id)",
            ),
            (
                "membership",
                "user_id",
                "private.company_participant_memberships",
                membership,
                "select,update(user_id)",
            ),
            (
                "enrolment",
                "user_id",
                "public.course_enrolments",
                enrolment,
                "select,update(user_id)",
            ),
            (
                "mark",
                "*",
                "private.course_attendance",
                mark,
                concat!(
                    "select,insert(session_id,user_id,state,minutes,",
                    "register_status,arrival_at,departure_at,staff_note),",
                    "update(state,minutes,register_status,arrival_at,",
                    "departure_at,staff_note,version,updated_at)",
                ),
            ),
            (
                "audit",
                "session_id,user_id,actor_id,old_state,new_state,reason",
                "private.course_attendance_audit",
                audit,
                "insert",
            ),
        ],
    )
}
