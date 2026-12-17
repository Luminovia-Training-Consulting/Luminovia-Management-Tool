use super::{APPLY, DECIDE, col};
use crate::commands::{Commands, member, path, scalar_field, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};
use std::io::{self, Write};

fn paired_claim(table: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "correct_claims"), "a")
            .and_where(col("a", "id").equals((table, "claim_id")))
            .and_where(col("a", "lecturer_id").equals((table, "lecturer_id")))
            .take(),
    )
}

fn amendment() -> Expr {
    let matching = Query::select()
        .expr(1)
        .from_as(("private", "correct_changes"), "d")
        .and_where(col("d", "id").equals(("assignment_amendments", "change_id")))
        .and_where(col("d", "claim_id").equals(("assignment_amendments", "claim_id")))
        .and_where(col("d", "lecturer_id").equals(("assignment_amendments", "lecturer_id")))
        .take();
    Expr::col("manager_id")
        .eq(uid())
        .and(Expr::col("approval_mode").eq("staff_correction"))
        .and(Expr::exists(matching))
}

fn manager() -> Expr {
    let roles = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "r",
            col("r", "role").equals(("u", "role")),
        )
        .and_where(col("u", "user_id").equals(("profiles", "id")))
        .and_where(col("r", "permission").eq("jobs.manage"))
        .take();
    Expr::col("active").and(Expr::exists(roles))
}

fn audit() -> Expr {
    let event = |action: &'static str, table: &'static str| {
        Expr::col("action")
            .eq(action)
            .and(member("resource_id", table, "id"))
    };
    Expr::col("actor_id")
        .eq(uid())
        .and(event("job.staff_direct_edit", "correct_jobs").or(event(
            "assignment.change.apply_direct_correction",
            "correct_changes",
        )))
}

pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let gate = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "correction_actor"))
            .take(),
    )
    .and(path().is_in([APPLY, DECIDE]));
    let own = || Expr::col("actor_id").eq(uid());
    let teacher = || member("user_id", "correct_claims", "lecturer_id");
    let run = || member("course_run_id", "correct_runs", "id");
    let course = || member("course_session_id", "correct_courses", "id");
    let attendance = || member("session_id", "correct_courses", "id");
    let slot = || member("session_id", "correct_slots", "id");
    let definitions = [
        (
            "receipts",
            "actor_id,request_id,request_digest,result,money_scope",
            "private.job_direct_edit_receipts",
            own(),
            "select,insert",
        ),
        (
            "people",
            "id,active",
            "public.profiles",
            Expr::col("id")
                .eq(uid())
                .or(member("id", "correction_claim_index", "lecturer_id")),
            "select,update(id)",
        ),
        (
            "topics",
            "user_id,topic_id",
            "public.lecturer_topics",
            member("user_id", "correction_claim_index", "lecturer_id"),
            "select,update(topic_id)",
        ),
        (
            "jobs",
            "id,title,description,location,terms,requires_contract,claim_deadline,currency,rate_unit,amount,total_amount,lifecycle_version,terms_version,capacity",
            "public.jobs",
            Expr::col("id").eq(setting_uuid("luminovia.edit_job")),
            "select,update(capacity,title,description,location,terms,requires_contract,claim_deadline,currency,rate_unit,amount,total_amount,lifecycle_version,terms_version)",
        ),
        (
            "claims",
            "id,lecturer_id",
            "public.job_claims",
            Expr::col("job_id")
                .eq(scalar_field("correct_jobs", "id"))
                .and(Expr::col("status").eq("confirmed")),
            "select,update(id)",
        ),
        (
            "runs",
            "id,venue,archived_at",
            "public.course_runs",
            Expr::col("id").eq(scalar_field("correction_source", "course_run_id")),
            "select,update(venue)",
        ),
        (
            "agreements",
            "id,parent_contract_id,version,effective_from,expires_at,status,revoked_at",
            "public.contracts",
            teacher(),
            "select",
        ),
        (
            "teacher",
            "user_id,role",
            "public.user_roles",
            teacher().and(Expr::col("role").is_in(["lecturer", "senior_lecturer"])),
            "select",
        ),
        (
            "other",
            "starts_at,ends_at",
            "public.assignment_sessions",
            member("lecturer_id", "correct_claims", "lecturer_id")
                .and(member("claim_id", "correct_claims", "id").not())
                .and(Expr::col("released_at").is_null()),
            "select",
        ),
        (
            "calendar",
            "starts_at,ends_at",
            "public.personal_events",
            teacher(),
            "select",
        ),
        (
            "blocked",
            "starts_at,ends_at",
            "public.lecturer_availability",
            teacher().and(Expr::col("kind").eq("unavailable")),
            "select",
        ),
        (
            "replacement",
            "id",
            "private.replacement_offers",
            member("original_claim_id", "correct_claims", "id").and(Expr::col("status").eq("open")),
            "select",
        ),
        (
            "slots",
            "id,claim_id,lecturer_id,starts_at,ends_at,released_at",
            "public.assignment_sessions",
            paired_claim("assignment_sessions"),
            "select,update(released_at),insert(claim_id,lecturer_id,starts_at,ends_at)",
        ),
        (
            "changes",
            "id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,manager_approved_by,manager_approved_at,staff_direct,version,applied_at,updated_at",
            "private.assignment_change_requests",
            Expr::col("staff_direct")
                .and(Expr::col("requester_id").eq(uid()))
                .and(Expr::col("manager_approved_by").eq(uid()))
                .and(Expr::col("lecturer_id").ne(uid()))
                .and(paired_claim("assignment_change_requests")),
            "select,insert,update(status,version,applied_at,updated_at)",
        ),
        (
            "amendments",
            "id,claim_id,change_id,version,original,accepted,manager_id,lecturer_id,approval_mode",
            "private.assignment_amendments",
            amendment(),
            "select,insert",
        ),
        (
            "ledger",
            "amendment_id,claim_id,organisation_id,currency,gross_amount,gross_total_amount,lecturer_net_amount,lecturer_net_total_amount,platform_amount,platform_total_amount,platform_percent",
            "private.assignment_financial_amendments",
            member("amendment_id", "correct_amendments", "id").and(member(
                "claim_id",
                "correct_claims",
                "id",
            )),
            "insert",
        ),
        (
            "outdated",
            "session_id,amendment_id",
            "private.assignment_session_supersessions",
            slot(),
            "select,insert",
        ),
        (
            "events",
            "change_id,actor_id,action,note,previous_version",
            "private.assignment_change_events",
            own()
                .and(Expr::col("action").eq("apply_staff_direct"))
                .and(member("change_id", "correct_changes", "id")),
            "insert",
        ),
        (
            "operations",
            "actor_id,request_id,payload,result",
            "private.assignment_change_operations",
            own().and(member("result", "correct_changes", "id")),
            "insert",
        ),
        (
            "readiness",
            "course_run_id,meeting_url,version,confirmed_at,updated_at",
            "private.course_readiness_settings",
            run(),
            "select,insert(course_run_id,meeting_url,version),update(meeting_url,version,updated_at)",
        ),
        (
            "ready_events",
            "course_run_id,actor_id,action,details",
            "private.course_readiness_events",
            own()
                .and(run())
                .and(Expr::col("action").eq("assignment_amendment")),
            "insert",
        ),
        ("managers", "id", "public.profiles", manager(), "select"),
        (
            "notify",
            "user_id,kind,resource_id,id,created_at",
            "public.notifications",
            Expr::col("kind")
                .eq("assignment_change")
                .and(member("resource_id", "correct_changes", "id"))
                .and(
                    Expr::col("user_id")
                        .eq(uid())
                        .or(member("user_id", "correct_managers", "id"))
                        .or(teacher()),
                ),
            "select(id,created_at),insert(user_id,kind,resource_id)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit(),
            "insert",
        ),
        (
            "courses",
            "id,course_run_id,starts_at,ends_at",
            "public.course_sessions",
            run(),
            "select,insert(course_run_id,starts_at,ends_at),delete,update(id)",
        ),
        (
            "retired",
            "course_session_id,group_id,course_session,offer_sessions",
            "private.shared_course_retired_sessions",
            course().and(member("group_id", "correct_changes", "id")),
            "insert",
        ),
        (
            "enrolled",
            "course_run_id",
            "public.course_enrolments",
            run(),
            "select",
        ),
        (
            "completed",
            "run_id",
            "private.course_completion_records",
            member("run_id", "correct_runs", "id"),
            "select",
        ),
        (
            "roll",
            "session_id",
            "private.course_attendance",
            attendance(),
            "select",
        ),
        (
            "attendance",
            "session_id",
            "private.course_attendance_audit",
            attendance(),
            "select",
        ),
        (
            "evidence",
            "session_id",
            "private.course_attendance_evidence",
            attendance(),
            "select",
        ),
        (
            "overrides",
            "course_session_id",
            "private.training_session_delivery",
            course(),
            "select",
        ),
        (
            "delivery",
            "session_id,latest_submission_id",
            "private.delivery_records",
            slot(),
            "select",
        ),
        (
            "timesheets",
            "session_id",
            "private.teaching_timesheets",
            slot(),
            "select",
        ),
        (
            "logs",
            "session_id",
            "private.course_lesson_log_versions",
            slot(),
            "select",
        ),
        (
            "offer_links",
            "id,job_id,course_session_id",
            "public.job_sessions",
            course(),
            "select,update(id)",
        ),
    ];
    c.install_built("correct_", gate, &definitions)
}
