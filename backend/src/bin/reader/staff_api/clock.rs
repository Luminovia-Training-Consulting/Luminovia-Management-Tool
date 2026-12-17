use super::{
    col, pair,
    time::{MANAGE, SAVE},
};
use crate::{
    commands::{Commands, member, path, setting_uuid, uid},
    reader_scope::teaching_role,
};
use sea_query::{Expr, ExprTrait, Query};

fn gate() -> Expr {
    let teacher = teaching_role();
    let save = path().eq(SAVE).and(teacher.clone());
    let manage = path().eq(MANAGE).and(col("a", "review").or(teacher));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "staff_time_actor"), "a")
            .and_where(save.or(manage))
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let review = path().eq(MANAGE).and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "staff_time_actor"))
            .and_where(Expr::col("review"))
            .take(),
    ));
    let own = || Expr::col("lecturer_id").eq(uid());
    let actor = || Expr::col("actor_id").eq(uid());
    let session = Expr::col("id")
        .eq(setting_uuid("luminovia.time_session"))
        .and(own().or(pair(
            ["id", "lecturer_id"],
            "staff_time_items",
            ["session_id", "lecturer_id"],
        )));
    let row = Expr::col("id")
        .eq(setting_uuid("luminovia.time_id"))
        .and(pair(
            ["session_id", "lecturer_id"],
            "staff_clock_sessions",
            ["id", "lecturer_id"],
        ))
        .and(own().or(review.clone()));
    let notice = review
        .and(Expr::col("kind").eq("timesheet_reviewed"))
        .and(pair(
            ["user_id", "resource_id"],
            "staff_time_items",
            ["lecturer_id", "id"],
        ));
    let defs = [
        (
            "profiles",
            "id,active",
            "public.profiles",
            Expr::col("id")
                .eq(uid())
                .or(member("id", "staff_time_items", "lecturer_id")),
            "select,update(id)",
        ),
        (
            "sessions",
            "id,claim_id,lecturer_id,starts_at,ends_at,released_at",
            "public.assignment_sessions",
            session,
            "select",
        ),
        (
            "claims",
            "id,status,lecturer_id",
            "public.job_claims",
            pair(
                ["id", "lecturer_id"],
                "staff_clock_sessions",
                ["claim_id", "lecturer_id"],
            ),
            "select,update(id)",
        ),
        (
            "billed",
            "claim_id",
            "public.invoice_items",
            member("claim_id", "staff_clock_claims", "id"),
            "select",
        ),
        (
            "rows",
            "id,session_id,lecturer_id,starts_at,ends_at,break_minutes,note,state,version,reviewed_by,reviewed_at,review_note,created_at,updated_at",
            "private.teaching_timesheets",
            row,
            "select,insert(id,session_id,lecturer_id,starts_at,ends_at,break_minutes,note),update(starts_at,ends_at,break_minutes,note,state,version,reviewed_by,reviewed_at,review_note,updated_at)",
        ),
        (
            "events",
            "timesheet_id,actor_id,action,before_state,after_state",
            "private.teaching_timesheet_history",
            actor()
                .and(member("timesheet_id", "staff_time_items", "id"))
                .and(Expr::col("action").is_in([
                    "saved",
                    "submit",
                    "approve",
                    "reject",
                    "request_correction",
                ])),
            "insert",
        ),
        (
            "requests",
            "actor_id,request_id,payload,result",
            "private.teaching_timesheet_requests",
            path()
                .eq(MANAGE)
                .and(actor())
                .and(Expr::col("request_id").eq(setting_uuid("luminovia.time_request"))),
            "select,insert",
        ),
        (
            "audit",
            "actor_id,action,resource_id",
            "public.audit_events",
            actor()
                .and(member("resource_id", "staff_time_items", "id"))
                .and(Expr::col("action").is_in([
                    "timesheet.saved",
                    "timesheet.submit",
                    "timesheet.approve",
                    "timesheet.reject",
                    "timesheet.request_correction",
                ])),
            "insert",
        ),
        (
            "notice",
            "user_id,kind,resource_id,created_at,read_at",
            "public.notifications",
            notice,
            "select,insert(user_id,kind,resource_id),update(read_at,created_at)",
        ),
    ];
    c.install_built("staff_clock_", gate(), &defs)
}
