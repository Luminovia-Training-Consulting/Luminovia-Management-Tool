use crate::commands::member;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

fn restriction() -> Expr {
    let details = |field| Expr::col("details").binary(PgBinOper::CastJsonField, field);
    let target = Query::select()
        .columns(["issued_by", "course"])
        .expr(Expr::col("user_id").cast_as("text"))
        .expr(Expr::col("key_id").cast_as("text"))
        .from(("private", "ciw_target"))
        .take();
    Expr::col("action")
        .eq("course.enrolment.changed")
        .and(details("status").eq("enrolled"))
        .and(
            Expr::tuple([
                Expr::col("actor_id"),
                Expr::col("resource_id"),
                details("user_id"),
                details("integration_key_id"),
            ])
            .in_subquery(target),
        )
}

pub(super) fn audit() -> SelectStatement {
    Query::select()
        .columns(["actor_id", "action", "resource_id", "details"])
        .from(("public", "audit_events"))
        .and_where(restriction())
        .take()
}
pub(super) fn journal(login: &str) -> std::io::Result<SelectStatement> {
    let command = crate::audit_producers::INTEGRATION.service_command()?;
    Ok(Query::select()
        .columns([
            "id",
            "actor_id",
            "action",
            "resource_id",
            "details",
            "created_at",
        ])
        .from(("public", "audit_events"))
        .and_where(crate::worker_login::worker_session(login))
        .and_where(Expr::from(sea_query::Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
        .and_where(command)
        .and_where(restriction())
        .take())
}
pub(super) fn rooms() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("public", "chat_rooms"))
        .and_where(Expr::col("kind").eq("participant_course"))
        .and_where(member("course_run_id", "ciw_enrol", "course_run_id"))
        .take()
}
fn room_rows(table: (&'static str, &'static str), extra: &[&'static str]) -> SelectStatement {
    Query::select()
        .columns(["room_id", "user_id"])
        .columns(extra.iter().copied())
        .from(table)
        .and_where(member("room_id", "ciw_rooms", "id"))
        .and_where(member("user_id", "ciw_enrol", "user_id"))
        .take()
}
pub(super) fn origins() -> SelectStatement {
    room_rows(
        ("private", "participant_chat_origins"),
        &["assignment", "manual", "unknown"],
    )
}
pub(super) fn members() -> SelectStatement {
    room_rows(("public", "chat_members"), &["joined_at", "removed_at"])
}
