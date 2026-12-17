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
                    .join_as(
                        JoinType::InnerJoin,
                        ("private", "start_allocations"),
                        "x",
                        Expr::col(("x", "run_id"))
                            .equals(("r", "id"))
                            .and(Expr::col(("x", "lecturer_id")).equals(("a", "id"))),
                    )
                    .and_where(Expr::col(("a", "lecturer")))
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
                Expr::col("course_run_id")
                    .eq(target())
                    .and(Expr::col("user_id").eq(uid())),
                "select,insert(course_run_id,instruction_version,user_id)",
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
