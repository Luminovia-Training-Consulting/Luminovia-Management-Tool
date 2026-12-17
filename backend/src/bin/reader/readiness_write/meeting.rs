use super::*;

pub(super) fn install(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let has_actor = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "start_actor"))
            .take(),
    );
    c.install_built(
        "start_lock_",
        has_actor.and(path().is_in([
            "/rpc/acknowledge_course_instructions",
            "/rpc/save_readiness_task",
            "/rpc/save_readiness_settings",
            "/rpc/complete_readiness_task",
            "/rpc/mark_course_day_prepared",
            "/rpc/set_course_access_prepared",
            "/rpc/set_course_meeting_link",
            "/rpc/set_course_company_platform",
        ])),
        &[
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("resource_id").eq(target()))
                    .and(
                        Expr::col("action")
                            .eq("course.meeting_link.updated")
                            .and(member("resource_id", "start_meeting_scope", "id"))
                            .or(Expr::col("action")
                                .is_in([
                                    "course.preparation.settings_saved",
                                    "course.preparation.task_saved",
                                    "course.preparation.task_completed",
                                    "course.preparation.instructions_acknowledged",
                                ])
                                .and(member("resource_id", "start_allowed", "id"))),
                    ),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "start_link_",
        path()
            .is_in([
                "/rpc/set_course_meeting_link",
                "/rpc/set_course_company_platform",
            ])
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "start_meeting_scope"))
                    .take(),
            )),
        &[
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
                active_run(),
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
                "org",
                "id",
                "public.organisations",
                member("id", "start_meeting_scope", "organisation_id")
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                member("organisation_id", "start_meeting_scope", "organisation_id")
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "current",
                "course_run_id,url,version,company_platform",
                "private.course_meeting_links",
                member("course_run_id", "start_meeting_scope", "id")
                    .and(Expr::col("company_platform").not().or(actor("internal"))),
                "select,insert,update(url,version,company_platform)",
            ),
        ],
    )?;
    Ok(())
}
