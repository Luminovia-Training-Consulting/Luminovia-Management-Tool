use crate::commands::{Commands, member, uid};
use sea_query::{Expr, ExprTrait, Query};

fn target(field: &'static str) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(field)
                .from(("private", "release_target"))
                .take()
                .into(),
        ),
    )
}

fn room_scope(kind: &'static str, field: &'static str) -> Expr {
    Expr::col(field)
        .eq(target(field))
        .and(Expr::col("kind").eq(kind))
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let actor_gate = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "market_actor"))
            .and_where(Expr::col("teacher").or(Expr::col("manager")))
            .take(),
    );
    c.install_built(
        "release_write_",
        actor_gate,
        &[
            (
                "commands",
                "actor_id,request_id,payload,withdrawal_id",
                "private.assignment_withdrawal_commands",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
            (
                "actions",
                "actor_id,request_id,payload,result",
                "private.job_lifecycle_requests",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
        ],
    )?;

    // Keep the original retirement hook active for inconsistent historical rows.
    let pending = |table, key| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "pending")
                .and_where(Expr::col(("pending", key)).equals(("t", "id")))
                .and_where(Expr::col(("pending", "status")).eq("pending"))
                .take(),
        )
    };
    let retired = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "release_target"), "t")
        .and_where(pending("assignment_withdrawals", "claim_id").not())
        .and_where(pending("job_substitutions", "original_claim_id").not())
        .take();
    c.guard("release_retired", Expr::exists(retired))?;

    let has_target = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "release_target"))
            .take(),
    );
    let claim = || Expr::col("claim_id").eq(target("id"));
    let lecturer = || Expr::col("user_id").eq(target("lecturer_id"));
    let room = || member("room_id", "release_write_rooms", "id");
    let notice = |kind, field| {
        Expr::col("kind")
            .eq(kind)
            .and(Expr::col("resource_id").eq(target(field)))
    };
    c.install_built("release_write_", has_target, &[
        ("claims", "id,status", "public.job_claims", Expr::col("id").eq(target("id")), "select,update(status)"),
        ("jobs", "id,status,capacity,lifecycle_version,claim_deadline", "public.jobs", Expr::col("id").eq(target("job_id")), "select,update(capacity,status,lifecycle_version,claim_deadline)"),
        ("slots", "claim_id,released_at", "public.assignment_sessions", claim(), "select,update(released_at)"),
        ("events", "claim_id,actor_id,event_type", "public.claim_events", Expr::col("actor_id").eq(uid()).and(claim()).and(Expr::col("event_type").is_in(["cancelled", "substituted_out", "emergency_day_released"])), "insert"),
        ("items", "id,claim_id,lecturer_id,status,reason,review_reason,reviewed_by,resolved_at", "private.assignment_withdrawals", claim().and(Expr::col("lecturer_id").eq(target("lecturer_id"))), "select,insert(claim_id,lecturer_id,status,reason,resolved_at),update(status,review_reason,reviewed_by,resolved_at)"),
        ("audit", "actor_id,action,resource_id,details", "public.audit_events", Expr::col("actor_id").eq(uid()).and(Expr::col("action").is_in([
            "claim.cancelled", "assignment.emergency_day_released", "assignment.withdrawal_pending",
            "assignment.withdrawal_approved", "assignment.withdrawal_rejected", "assignment.withdrawal_withdrawn",
            "job.reopened_after_assignment_release", "assignment.lecturer_replaced",
        ])), "insert"),
        ("notices", "user_id,kind,resource_id,read_at,created_at,id", "public.notifications",
            notice("job_reopened", "job_id").or(notice("claim_cancelled", "id")).or(Expr::col("kind").is_in([
                "assignment_withdrawal_requested", "assignment_withdrawal_withdrawn", "assignment_withdrawal_approved", "assignment_withdrawal_rejected",
            ]).and(member("resource_id", "release_write_items", "id"))), "select,insert(user_id,kind,resource_id),update(read_at,created_at)"),
        ("runs", "id", "public.course_runs", Expr::col("id").eq(target("course_run_id")), "select,update(id)"),
        ("rooms", "id,owner_id,kind", "public.chat_rooms", room_scope("lecturer_course", "job_id").or(room_scope("participant_course", "course_run_id")), "select,update(owner_id)"),
        ("members", "room_id,user_id,removed_at", "public.chat_members", room().and(lecturer()), "select,update(removed_at)"),
        ("origins", "room_id,user_id,assignment,manual,unknown", "private.participant_chat_origins", room().and(lecturer()), "select,update(assignment)"),
    ])
}
