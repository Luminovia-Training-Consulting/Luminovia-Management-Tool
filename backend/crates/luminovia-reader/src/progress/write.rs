use crate::commands::{Commands, member, scalar_field, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Query};

fn filtered(relation: &'static str, field: &'static str, filter: &'static str) -> Expr {
    Expr::from(
        Query::select()
            .column(field)
            .from(("private", relation))
            .and_where(Expr::col(filter))
            .take(),
    )
}
fn context(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "progress_context"))
            .and_where(predicate)
            .take(),
    )
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "progress_lock_",
        context(Expr::col("writable").and(Expr::col("route").is_in([
            "/rpc/course_completion_policy_action",
            "/rpc/confirm_course_closeout",
        ]))),
        &[
            (
                "install",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(singleton)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                Expr::col("id")
                    .eq(scalar_field("progress_context", "id"))
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id")
                    .eq(scalar_field("progress_context", "organisation_id"))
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
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                Expr::col("organisation_id")
                    .eq(scalar_field("progress_context", "organisation_id"))
                    .and(Expr::col("enabled").and(Expr::col("activation"))),
                "select,update(organisation_id)",
            ),
            (
                "auth",
                "id",
                "auth.users",
                Expr::col("id").eq(uid()),
                "select,update(id)",
            ),
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "user_id,role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
            (
                "client",
                "user_id",
                "public.client_organisation_memberships",
                Expr::col("user_id").eq(uid()).and(
                    Expr::col("organisation_id")
                        .eq(scalar_field("progress_context", "organisation_id"))
                        .and(Expr::col("removed_at").is_null()),
                ),
                "select,update(user_id)",
            ),
        ],
    )?;
    let policy = Expr::col("created_by")
        .eq(uid())
        .and(Expr::col("run_id").eq(filtered("progress_context", "id", "manager")));
    let member_scope = Expr::col("status").eq("active").and(
        Expr::col("user_id").ne(uid()).and(
            Expr::col("organisation_id")
                .eq(scalar_field("progress_context", "organisation_id"))
                .and(Expr::col("user_id").eq(filtered("progress_subject", "user_id", "active"))),
        ),
    );
    let enrolment = Expr::col("user_id").ne(uid()).and(
        Expr::col("status").is_in(["enrolled", "completed"]).and(
            Expr::col("course_run_id")
                .eq(scalar_field("progress_context", "id"))
                .and(Expr::col("user_id").eq(filtered("progress_subject", "user_id", "active"))),
        ),
    );
    let pin = Expr::col("user_id").ne(uid()).and(
        Expr::col("status").is_in(["enrolled", "completed"]).and(
            Expr::col("course_run_id")
                .eq(filtered("progress_context", "id", "manager"))
                .and(Expr::col("user_id").eq(filtered("progress_subject", "user_id", "active"))),
        ),
    );
    let verification = Expr::col("actor_id").eq(uid()).and(
        Expr::col("user_id").ne(uid()).and(
            Expr::col("user_id")
                .eq(filtered("progress_subject", "user_id", "active"))
                .and(
                    Expr::col("run_id")
                        .eq(scalar_field("progress_context", "id"))
                        .and(
                            Expr::col("requirement")
                                .eq("verification")
                                .or(scalar_field("progress_context", "manager")),
                        ),
                ),
        ),
    );
    let audit = Expr::col("actor_id").eq(uid()).and(
        Expr::col("resource_id")
            .eq(scalar_field("progress_context", "id"))
            .and(Expr::col("action").is_in([
                "course_completion_policy.publish",
                "course_completion_policy.pin",
                "course_completion_policy.verify",
                "course_completion_policy.exception",
            ])),
    );
    let gate = context(
        Expr::col("writable")
            .and(Expr::col("route").eq("/rpc/course_completion_policy_action"))
            .and(Expr::col("manager").or(Expr::col("teacher"))),
    );
    c.install_built(
        "progress_set_",
        gate,
        &[
            (
                "policy",
                concat!(
                    "run_id,version,attendance_percent,assignment_id,competency_pin,",
                    "competency_id,minimum_level_id,lecturer_verification,target_at,created_by"
                ),
                "private.course_completion_policies",
                policy,
                "insert",
            ),
            (
                "member",
                "user_id",
                "private.company_participant_memberships",
                member_scope,
                "select,update(user_id)",
            ),
            (
                "enrolment",
                "user_id,course_completion_policy_version",
                "public.course_enrolments",
                enrolment,
                "select,update(user_id)",
            ),
            (
                "pin",
                "course_completion_policy_version",
                "public.course_enrolments",
                pin,
                "update(course_completion_policy_version)",
            ),
            (
                "verification",
                "run_id,user_id,policy_version,requirement,revision,accepted,reason,actor_id",
                "private.course_completion_verifications",
                verification,
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )?;
    let review = Expr::col("course_run_id")
        .eq(scalar_field("progress_context", "id"))
        .and(Expr::col("reviewed_by").eq(uid()));
    let task =
        Expr::col("creator_id").eq(uid()).and(
            Expr::col("scope")
                .eq("operations")
                .and(Expr::col("state").eq("open").and(
                    Expr::col("source_message_id").is_null().and(
                        scalar_field("progress_context", "staff").and(member(
                            "assignee_id",
                            "progress_staff",
                            "id",
                        )),
                    ),
                )),
        );
    let history = Expr::col("actor_id").eq(uid()).and(
        Expr::col("before_state").is_null().and(
            Expr::col("task_id")
                .eq(setting_uuid("luminovia.progress_task"))
                .and(member("task_id", "progress_own_tasks", "id")),
        ),
    );
    let notice = Expr::col("kind").eq("task_assigned").and(
        Expr::col("user_id").ne(uid()).and(
            Expr::col("resource_id")
                .eq(setting_uuid("luminovia.progress_task"))
                .and(
                    Expr::tuple([Expr::col("resource_id"), Expr::col("user_id")]).in_subquery(
                        Query::select()
                            .columns(["id", "assignee_id"])
                            .from(("private", "progress_own_tasks"))
                            .take(),
                    ),
                ),
        ),
    );
    let gate = context(
        Expr::col("manager")
            .and(Expr::col("jobs"))
            .and(Expr::col("internal"))
            .and(Expr::col("premium"))
            .and(Expr::col("route").eq("/rpc/confirm_course_closeout")),
    );
    c.install_built(
        "progress_make_",
        gate,
        &[
            (
                "review",
                "course_run_id,reviewed_by,review_token,exceptions,followups",
                "private.course_closeout_reviews",
                review,
                "insert",
            ),
            (
                "task",
                concat!(
                    "id,creator_id,assignee_id,scope,title,description,state,",
                    "due_at,time_zone,source_message_id,client_id,request_payload"
                ),
                "private.work_tasks",
                task,
                concat!(
                    "select(id),insert(creator_id,assignee_id,scope,title,description,",
                    "state,due_at,time_zone,source_message_id,client_id,request_payload)"
                ),
            ),
            (
                "history",
                "task_id,actor_id,before_state,after_state",
                "private.work_task_history",
                history,
                "insert",
            ),
            (
                "notice",
                "user_id,kind,resource_id,created_at,read_at,id",
                "public.notifications",
                notice,
                concat!(
                    "insert(user_id,kind,resource_id),select(user_id,kind,",
                    "resource_id,id,created_at),update(created_at,read_at)"
                ),
            ),
        ],
    )
}
