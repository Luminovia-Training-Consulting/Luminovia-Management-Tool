use crate::commands::{Definition, filtered_member, member, scalar_field, uid};
use sea_query::{Expr, ExprTrait};

pub(super) fn definitions() -> [Definition<Expr>; 6] {
    [
        (
            "notices",
            "user_id,kind,resource_id,id,created_at",
            "public.notifications",
            Expr::col("user_id")
                .eq(scalar_field("allocation_scope", "teacher"))
                .and(Expr::col("kind").eq("claim_confirmed"))
                .and(member("resource_id", "allocate_claims", "id")),
            "select(id,created_at),insert(user_id,kind,resource_id)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("action").eq("assignment.manually_confirmed"))
                .and(member("resource_id", "allocate_claims", "id")),
            "insert",
        ),
        (
            "runs",
            "id",
            "public.course_runs",
            Expr::col("id")
                .eq(scalar_field("allocation_terms", "course_run_id"))
                .and(Expr::col("archived_at").is_null()),
            "select,update(id)",
        ),
        (
            "rooms",
            "id,job_id,course_run_id,kind,owner_id",
            "public.chat_rooms",
            Expr::col("job_id")
                .eq(scalar_field("allocation_scope", "offer"))
                .or(Expr::col("course_run_id")
                    .eq(scalar_field("allocation_terms", "course_run_id"))
                    .and(Expr::col("kind").eq("participant_course"))),
            "select,insert(job_id),update(owner_id)",
        ),
        (
            "members",
            "room_id,user_id,removed_at,joined_at",
            "public.chat_members",
            member("room_id", "allocate_rooms", "id")
                .and(Expr::col("user_id").eq(scalar_field("allocation_scope", "teacher"))),
            "select,insert(room_id,user_id),update(removed_at,joined_at)",
        ),
        (
            "origins",
            "room_id,user_id,assignment,manual,unknown",
            "private.participant_chat_origins",
            filtered_member(
                "room_id",
                "allocate_rooms",
                "id",
                Expr::col("kind").eq("participant_course"),
            )
            .and(Expr::col("user_id").eq(scalar_field("allocation_scope", "teacher"))),
            "select,insert(room_id,user_id,assignment,unknown),update(assignment,manual,unknown)",
        ),
    ]
}
