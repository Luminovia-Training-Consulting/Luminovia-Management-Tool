//! Personal, assigned and global calendar projections.
use crate::commands::{path, scalar_field};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn planner_personal() -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "title",
            "description",
            "starts_at",
            "ends_at",
            "time_zone",
            "meeting_url",
            "edit_version",
            "user_id",
            "recurrence_series_id",
        ])
        .from(("public", "personal_events"))
        .and_where(Expr::col("user_id").eq(scalar_field("planner_access", "id")))
        .take()
}
pub(super) fn planner_slots() -> SelectStatement {
    let calendar_path = path().is_in([
        "/rpc/personal_calendar_window",
        "/rpc/calendar_assignment_start",
    ]);
    let own_slot = Expr::col(("s", "lecturer_id")).equals(("a", "id"));
    let company_slot = calendar_path.and(super::scope::company_job(Expr::col(("c", "job_id"))));
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "lecturer_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("c", "job_id"),
            ("s", "claim_id"),
        ])
        .from_as(("private", "planner_access"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "claim_id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("s", "lecturer_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "planner_metadata"),
            "m",
            Expr::col(("m", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .and_where(own_slot.or(company_slot))
        .and_where(path().is_in([
            "/rpc/personal_calendar_window",
            "/rpc/calendar_assignment_start",
            "/rpc/my_job_allocation",
            "/rpc/assignment_case_rows",
        ]))
        .take()
}
pub(super) fn planner_assigned() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("j", "title"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("j", "time_zone"),
        ])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "planner_access"),
            "a",
            Expr::col(("a", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("a", "id")).equals(("s", "lecturer_id"))),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take()
}
pub(super) fn planner_reserved() -> SelectStatement {
    Query::select()
        .columns(["starts_at", "ends_at"])
        .from_as(("public", "assignment_sessions"), "s")
        .and_where(Expr::col(("s", "lecturer_id")).eq(scalar_field("planner_access", "id")))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take()
}
pub(super) fn planner_global() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "id"),
            ("e", "title"),
            ("e", "description"),
            ("e", "starts_at"),
            ("e", "ends_at"),
            ("e", "time_zone"),
            ("e", "link_url"),
            ("e", "published"),
            ("e", "archived_at"),
            ("e", "version"),
            ("e", "updated_at"),
        ])
        .from_as(("public", "global_events"), "e")
        .join_as(
            JoinType::CrossJoin,
            ("private", "planner_access"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "manager"))
                .or(Expr::col(("e", "published")).and(Expr::col(("e", "archived_at")).is_null())),
        )
        .take()
}
