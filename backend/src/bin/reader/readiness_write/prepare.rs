use super::*;

pub(super) fn install(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "start_confirm_",
        path().is_in(["/rpc/mark_course_day_prepared", "/rpc/set_course_access_prepared"])
            .and(Expr::exists(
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
            )),
        &[
            ("days", "course_run_id,lecturer_id,teaching_day,schedule_key,prepared_at", "private.course_prepared_days", Expr::col("lecturer_id").eq(uid()).and(Expr::col("course_run_id").eq(target())).and(path().eq("/rpc/mark_course_day_prepared")), "select,insert(course_run_id,lecturer_id,teaching_day,schedule_key,prepared_at),update(schedule_key,prepared_at)"),
            ("access", "course_run_id,lecturer_id,access_key,confirmed_at", "private.course_access_preparation", Expr::col("lecturer_id").eq(uid()).and(Expr::col("course_run_id").eq(target())).and(path().eq("/rpc/set_course_access_prepared")), "select,insert(course_run_id,lecturer_id,access_key,confirmed_at),update(access_key,confirmed_at),delete"),
            ("activity", "id,actor_id,action,resource_id,created_at", "private.administration_activity", Expr::col("actor_id").eq(uid()).and(Expr::col("resource_id").eq(target())).and(Expr::col("action").is_in(["course.preparation.day_confirmed", "course.preparation.access_confirmed", "course.preparation.access_reopened"])), "insert"),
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
