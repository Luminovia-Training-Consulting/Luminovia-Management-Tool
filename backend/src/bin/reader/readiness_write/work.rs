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
    let work_actor =
        Expr::exists(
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
                Expr::col("actor_id")
                    .eq(uid())
                    .and(member("run_id", "training_check_run", "id")),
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
