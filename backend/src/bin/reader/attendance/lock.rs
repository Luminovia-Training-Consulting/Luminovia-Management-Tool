use crate::commands::{Commands, scalar_field};
use sea_query::{Expr, ExprTrait, Query};

fn exists_keys(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "att_keys"))
            .and_where(predicate)
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let routes = [
        "/rpc/sign_course_lesson_log",
        "/rpc/save_course_session_attendance",
        "/rpc/import_course_session_attendance",
        "/rpc/inspect_retained_course_attendance",
        "/rpc/confirm_course_sessions",
    ];
    let key_action = |route: &'static str,
                      field: &'static str,
                      action: &'static str,
                      role: Option<&'static str>| {
        let mut q = Query::select();
        q.expr(Expr::val(1))
            .from_as(("private", "att_keys"), "k")
            .and_where(Expr::col(("k", "route")).eq(route))
            .and_where(Expr::col(("audit_events", "resource_id")).equals(("k", field)))
            .and_where(Expr::col(("audit_events", "action")).eq(action));
        if let Some(role) = role {
            q.and_where(Expr::col(("k", role)).eq(true));
        }
        Expr::exists(q.take())
    };
    let events = Expr::col("actor_id").eq(crate::commands::uid()).and(
        key_action(
            "/rpc/sign_course_lesson_log",
            "session_key",
            "course_lesson_log.signed",
            Some("teacher"),
        )
        .or(key_action(
            "/rpc/import_course_session_attendance",
            "session_key",
            "course.attendance_imported",
            None,
        ))
        .or(key_action(
            "/rpc/inspect_retained_course_attendance",
            "run_key",
            "course.retained_attendance_inspected",
            Some("admin"),
        ))
        .or(key_action(
            "/rpc/confirm_course_sessions",
            "run_key",
            "course.preparation.sessions_confirmed",
            Some("manager"),
        )),
    );
    c.install_built(
        "att_lock_",
        exists_keys(Expr::col("route").is_in(routes)),
        &[
            (
                "actor",
                "id,display_name",
                "public.profiles",
                Expr::col("id")
                    .eq(crate::commands::uid())
                    .and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "user_id,role",
                "public.user_roles",
                Expr::col("user_id").eq(crate::commands::uid()),
                "select,update(user_id)",
            ),
            (
                "platform",
                "singleton",
                "private.platform_lms_settings",
                Expr::col("singleton").and(Expr::col("enabled")),
                "select,update(singleton)",
            ),
            (
                "events",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                events,
                "insert",
            ),
        ],
    )?;

    let ready_gate = exists_keys(
        Expr::col("manager")
            .and(Expr::col("edition").eq("internal"))
            .and(Expr::col("route").eq("/rpc/confirm_course_sessions")),
    );
    let run_key = scalar_field("att_keys", "run_key");
    c.install_built(
        "att_ready_",
        ready_gate,
        &[
            (
                "run",
                "id",
                "public.course_runs",
                Expr::col("id")
                    .eq(run_key.clone())
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "settings",
                concat!(
                    "course_run_id,version,confirmed_schedule,confirmed_staffing,",
                    "confirmed_by,confirmed_at,updated_at",
                ),
                "private.course_readiness_settings",
                Expr::col("course_run_id").eq(run_key.clone()),
                concat!(
                    "select,insert(course_run_id),update(version,",
                    "confirmed_schedule,confirmed_staffing,confirmed_by,",
                    "confirmed_at,updated_at)",
                ),
            ),
            (
                "requests",
                "actor_id,request_id,payload,result",
                "private.course_readiness_requests",
                Expr::col("actor_id").eq(crate::commands::uid()),
                "select,insert",
            ),
            (
                "events",
                "course_run_id,actor_id,action,details",
                "private.course_readiness_events",
                Expr::col("course_run_id")
                    .eq(run_key)
                    .and(Expr::col("actor_id").eq(crate::commands::uid()))
                    .and(Expr::col("action").eq("sessions_confirmed")),
                "insert",
            ),
        ],
    )?;
    Ok(())
}
