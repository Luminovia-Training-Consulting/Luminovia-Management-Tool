//! Course readiness command scopes for the offline installer. The target and
//! actor come exclusively from the session-scoped, operational actor view.
use crate::commands::{Commands, member, path, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

mod edit {
    use super::*;

    pub(super) fn install(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "start_done_",
            path().eq("/rpc/complete_readiness_task"),
            &[(
                "tasks",
                "id,course_run_id,version,archived_at,completed_at,completed_by",
                "private.course_readiness_tasks",
                member("course_run_id", "start_allowed", "id").and(
                    Expr::col("responsible_user_id")
                        .eq(uid())
                        .or(actor("manager"))
                        .or(company_member_of_task()),
                ),
                "select,update(completed_at,completed_by,archived_at,version)",
            )],
        )?;
        c.install_built(
        "start_edit_",
        path()
            .eq("/rpc/save_readiness_task")
            .and(internal_manager_or_company_member()),
        &[
            (
                "tasks",
                "*",
                "private.course_readiness_tasks",
                Expr::col("course_run_id").eq(target()),
                "select,insert(course_run_id,title,responsible_user_id,required,due_at),update(title,responsible_user_id,required,due_at,completed_at,completed_by,archived_at,version)",
            ),
            (
                "people",
                "id",
                "public.profiles",
                Expr::col("active").and(
                    Expr::col("id")
                        .eq(uid())
                        .or(Expr::col("id").in_subquery(
                            Query::select()
                                .column("lecturer_id")
                                .from(("private", "start_allocations"))
                                .and_where(Expr::col("run_id").eq(target()))
                                .take(),
                        ))
                        .or(Expr::col("id").in_subquery(
                            Query::select()
                                .column(("m", "user_id"))
                                .from_as(("public", "client_organisation_memberships"), "m")
                                .join_as(
                                    JoinType::InnerJoin,
                                    ("private", "start_allowed"),
                                    "r",
                                    Expr::col(("r", "organisation_id"))
                                        .equals(("m", "organisation_id")),
                                )
                                .and_where(Expr::col(("r", "id")).eq(target()))
                                .and_where(Expr::col(("r", "archived_at")).is_null())
                                .and_where(Expr::col(("m", "removed_at")).is_null())
                                .and_where(Expr::exists(
                                    Query::select()
                                        .expr(Expr::val(1))
                                        .from_as(("public", "user_roles"), "u")
                                        .and_where(
                                            Expr::col(("u", "user_id")).equals(("m", "user_id")),
                                        )
                                        .and_where(Expr::col(("u", "role")).eq("client"))
                                        .take(),
                                ))
                                .take(),
                        )),
                ),
                "select,update(id)",
            ),
        ],
    )?;
        c.install_built(
        "start_settings_",
        path()
            .eq("/rpc/save_readiness_settings")
            .and(internal_manager_or_company_member()),
        &[(
            "row",
            "*",
            "private.course_readiness_settings",
            Expr::col("course_run_id").eq(target()),
            "select,insert(course_run_id),update(version,materials_required,customer_required,contact_required,agreement_required,instructions_required,instruction_version,instructions,meeting_url,preparation_deadline,updated_at)",
        )],
    )?;
        Ok(())
    }
}
mod meeting {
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
                                        "course.preparation.instructions_reopened",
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
}
mod prepare {
    use super::*;

    pub(super) fn install(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let assigned_to_target = Expr::col("lecturer_id").in_subquery(
            Query::select()
                .column("lecturer_id")
                .from(("private", "start_allocations"))
                .and_where(Expr::col("run_id").eq(target()))
                .take(),
        );
        let lecturer_or_manager = Expr::col("lecturer_id")
            .eq(uid())
            .or(internal_manager().and(assigned_to_target));
        c.install_built(
        "start_confirm_",
        path().is_in(["/rpc/mark_course_day_prepared", "/rpc/set_course_access_prepared"])
            .and(internal_manager().or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "start_actor"), "a")
                    .join_as(
                        JoinType::InnerJoin,
                        ("private", "start_allocations"),
                        "x",
                        Expr::col(("x", "run_id")).equals(("a", "target"))
                            .and(Expr::col(("x", "lecturer_id")).equals(("a", "id"))),
                    )
                    .take(),
            ))),
        &[
            ("days", "course_run_id,lecturer_id,teaching_day,schedule_key,prepared_at", "private.course_prepared_days", lecturer_or_manager.clone().and(Expr::col("course_run_id").eq(target())).and(path().eq("/rpc/mark_course_day_prepared")), "select,insert(course_run_id,lecturer_id,teaching_day,schedule_key,prepared_at),update(schedule_key,prepared_at),delete"),
            ("access", "course_run_id,lecturer_id,access_key,confirmed_at", "private.course_access_preparation", lecturer_or_manager.and(Expr::col("course_run_id").eq(target())).and(path().eq("/rpc/set_course_access_prepared")), "select,insert(course_run_id,lecturer_id,access_key,confirmed_at),update(access_key,confirmed_at),delete"),
            ("activity", "id,actor_id,action,resource_id,created_at", "private.administration_activity", Expr::col("actor_id").eq(uid()).and(Expr::col("resource_id").eq(target())).and(Expr::col("action").is_in(["course.preparation.day_confirmed", "course.preparation.day_reopened", "course.preparation.access_confirmed", "course.preparation.access_reopened"])), "insert"),
        ],
    )?;
        c.install_built(
        "start_teach_",
        path().eq("/rpc/save_teaching_preparation").and(actor("internal")),
        &[
            ("claims", "id", "public.job_claims", Expr::col("lecturer_id").eq(uid()).and(Expr::col("status").eq("confirmed")).and(Expr::exists(Query::select().expr(Expr::val(1)).from_as(("public", "assignment_sessions"), "s").and_where(Expr::col(("s", "claim_id")).equals(("job_claims", "id"))).and_where(Expr::col(("s", "lecturer_id")).eq(uid())).and_where(Expr::col(("s", "released_at")).is_null()).take())), "select,update(id)"),
            ("checks", "claim_id,materials_ready,location_ready,contact_ready,version,updated_at", "private.teaching_preparation", member("claim_id", "start_teach_claims", "id"), "select,insert(claim_id),update(materials_ready,location_ready,contact_ready,version,updated_at)"),
        ],
    )?;
        c.install_built(
        "start_assign_",
        path().eq("/rpc/set_course_start_responsibility").and(internal_manager()),
        &[
            ("profiles", "id", "public.profiles", Expr::col("active").and(member("id", "start_staff", "id")), "select,update(id)"),
            ("run", "id", "public.course_runs", active_run(), "select,update(id)"),
            ("policy", "course_run_id,responsible_user_id,backup_user_id,version,checked_at", "private.course_start_policies", member("course_run_id", "start_assign_run", "id"), "select,insert(course_run_id,responsible_user_id,backup_user_id,version),update(responsible_user_id,backup_user_id,version,checked_at)"),
        ],
    )?;
        Ok(())
    }
}
mod task {
    use super::*;

    pub(super) fn install(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let task_paths = path().is_in([
            "/rpc/acknowledge_course_instructions",
            "/rpc/save_readiness_task",
            "/rpc/save_readiness_settings",
            "/rpc/complete_readiness_task",
        ]);
        let task_permission = task_paths.and(Expr::exists(allowed()));
        c.install_built(
            "start_task_",
            task_permission,
            &[
                (
                    "run",
                    "id",
                    "public.course_runs",
                    Expr::col("id").eq(target()),
                    "select,update(id)",
                ),
                (
                    "requests",
                    "actor_id,request_id,payload,result",
                    "private.course_readiness_requests",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
                (
                    "events",
                    "course_run_id,actor_id,action,details",
                    "private.course_readiness_events",
                    Expr::col("course_run_id")
                        .eq(target())
                        .and(Expr::col("actor_id").eq(uid()))
                        .and(Expr::col("action").is_in([
                            "task_saved",
                            "settings_saved",
                            "task_completed",
                            "instructions_acknowledged",
                            "instructions_reopened",
                        ])),
                    "insert",
                ),
            ],
        )?;
        c.install_built(
            "start_ack_",
            path()
                .eq("/rpc/acknowledge_course_instructions")
                .and(Expr::exists(
                    allowed()
                        .and_where(
                            Expr::col(("a", "manager"))
                                .and(Expr::col(("a", "internal")))
                                .or(Expr::col(("a", "lecturer")).and(Expr::exists(
                                    Query::select()
                                        .expr(Expr::val(1))
                                        .from_as(("private", "start_allocations"), "x")
                                        .and_where(Expr::col(("x", "run_id")).equals(("r", "id")))
                                        .and_where(
                                            Expr::col(("x", "lecturer_id")).equals(("a", "id")),
                                        )
                                        .take(),
                                ))),
                        )
                        .take(),
                )),
            &[
                (
                    "instructions",
                    "course_run_id,instruction_version,instructions",
                    "private.course_readiness_settings",
                    Expr::col("course_run_id").eq(target()),
                    "select,update(course_run_id)",
                ),
                (
                    "receipts",
                    "id,course_run_id,instruction_version,user_id",
                    "private.course_instruction_receipts",
                    Expr::col("course_run_id").eq(target()).and(
                        Expr::col("user_id").eq(uid()).or(internal_manager().and(
                            Expr::col("user_id").in_subquery(
                                Query::select()
                                    .column("lecturer_id")
                                    .from(("private", "start_allocations"))
                                    .and_where(Expr::col("run_id").eq(target()))
                                    .take(),
                            ),
                        )),
                    ),
                    "select,insert(course_run_id,instruction_version,user_id),delete",
                ),
            ],
        )?;
        Ok(())
    }

    fn allowed() -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "start_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "start_allowed"),
                "r",
                Expr::col(("r", "id")).equals(("a", "target")),
            )
            .take()
    }
}
mod work {
    use super::*;

    pub(super) fn install(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let work_permission = path()
            .is_in(["/rpc/save_work_task", "/rpc/escalate_training_issue"])
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "work_actor"))
                    .take(),
            ));
        let work_actor = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "work_actor"))
                .and_where(Expr::col("staff").and(
                    Expr::col("jobs").or(Expr::col("id").equals(("work_tasks", "assignee_id"))),
                ))
                .take(),
        );
        let work_task_restriction =
            Expr::col("creator_id")
                .eq(uid())
                .or(Expr::col(("work_tasks", "scope"))
                    .eq("operations")
                    .and(work_actor));
        let work_visible = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "work_visible"), "t")
            .and_where(Expr::col(("t", "id")).equals(("notifications", "resource_id")))
            .and_where(Expr::col(("t", "assignee_id")).equals(("notifications", "user_id")))
            .and_where(Expr::col(("t", "scope")).eq("operations"))
            .take();
        let people_staff = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "work_actor"))
                .and_where(Expr::col("staff"))
                .take(),
        );
        let people_role = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("profiles", "id")))
                .and_where(Expr::col(("u", "role")).is_in([
                    "admin",
                    "owner",
                    "management",
                    "senior_lecturer",
                    "lecturer",
                ]))
                .take(),
        );
        c.install_built(
        "work_edit_",
        work_permission,
        &[
            (
                "tasks",
                "*",
                "private.work_tasks",
                work_task_restriction,
                "select,insert(creator_id,assignee_id,scope,title,description,state,due_at,time_zone,source_message_id,client_id,request_payload),update(title,description,state,due_at,time_zone,scope,assignee_id,version,updated_at)",
            ),
            (
                "history",
                "task_id,actor_id,before_state,after_state",
                "private.work_task_history",
                Expr::col("actor_id").eq(uid()).and(member("task_id", "work_visible", "id")),
                "insert",
            ),
            (
                "sources",
                "id",
                "public.messages",
                Expr::col("deleted_at").is_null().and(member("room_id", "reader_task_rooms", "id")),
                "select",
            ),
            (
                "people",
                "id",
                "public.profiles",
                Expr::col("active")
                    .and(Expr::col("id").eq(uid()).or(people_staff))
                    .and(people_role),
                "select",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "notice",
                "user_id,kind,resource_id,created_at,read_at,id",
                "public.notifications",
                Expr::col("kind").eq("task_assigned").and(Expr::exists(work_visible)),
                "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
            ),
        ],
    )?;

        let training_permission = path()
            .is_in([
                "/rpc/acknowledge_training_issue",
                "/rpc/escalate_training_issue",
            ])
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "work_actor"))
                    .and_where(Expr::col("internal"))
                    .and_where(Expr::col("jobs"))
                    .and_where(Expr::col("courses"))
                    .take(),
            ));
        c.install_built(
            "training_check_",
            training_permission,
            &[
                (
                    "run",
                    "id",
                    "public.course_runs",
                    active_run(),
                    "select,update(id)",
                ),
                (
                    "receipts",
                    "run_id,actor_id,issue,fingerprint,acknowledged_at",
                    "private.training_control_acknowledgements",
                    Expr::col("actor_id").eq(uid()).and(member(
                        "run_id",
                        "training_check_run",
                        "id",
                    )),
                    "select,insert,update(fingerprint,acknowledged_at),delete",
                ),
                (
                    "tasks",
                    "run_id,issue,fingerprint,task_id",
                    "private.training_control_escalations",
                    member("run_id", "training_check_run", "id"),
                    "select,insert,update(task_id)",
                ),
            ],
        )?;
        Ok(())
    }
}
fn actor(column: &'static str) -> Expr {
    let source = Query::select()
        .column(column)
        .from(("private", "start_actor"))
        .take();
    Expr::SubQuery(None, Box::new(source.into()))
}

fn target() -> Expr {
    actor("target")
}

fn active_run() -> Expr {
    Expr::col("id")
        .eq(target())
        .and(Expr::col("archived_at").is_null())
}

fn internal_manager() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .expr(Expr::col("internal").and(Expr::col("manager")))
                .from(("private", "start_actor"))
                .take()
                .into(),
        ),
    )
}

fn internal_manager_or_company_member() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "start_actor"), "a")
            .and_where(Expr::col(("a", "internal")))
            .and_where(
                Expr::col(("a", "manager")).or(Expr::col(("a", "client")).and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "start_allowed"), "r")
                        .join_as(
                            JoinType::InnerJoin,
                            ("private", "dashboard_memberships"),
                            "m",
                            Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .and_where(Expr::col(("r", "id")).equals(("a", "target")))
                        .and_where(Expr::col(("r", "archived_at")).is_null())
                        .take(),
                ))),
            )
            .take(),
    )
}

fn company_member_of_task() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "start_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "start_allowed"),
                "r",
                Expr::col(("r", "id")).equals(("course_readiness_tasks", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
            )
            .and_where(Expr::col(("a", "internal")))
            .and_where(Expr::col(("a", "client")))
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .take(),
    )
}

pub(crate) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    meeting::install(c)?;
    prepare::install(c)?;
    task::install(c)?;
    work::install(c)?;
    edit::install(c)
}
