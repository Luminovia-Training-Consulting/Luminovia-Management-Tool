use super::col;
use crate::{
    commands::{path, setting_uuid},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
pub(super) const SAVE: &str = "/rpc/save_timesheet";
pub(super) const MANAGE: &str = "/rpc/manage_timesheet";
const HISTORY: &str = "/rpc/timesheet_history";
const LIST: &str = "/rpc/timesheets";
pub(super) fn actor() -> SelectStatement {
    super::actor([LIST, HISTORY, SAVE, MANAGE])
        .columns([("p", "id"), ("p", "time_zone")])
        .expr_as(grant("finance.manage"), "review")
        .and_where(col("p", "id").equals(("i", "id")))
        .from_as(("public", "profiles"), "p")
        .take()
}
pub(super) fn items() -> SelectStatement {
    let own = col("t", "lecturer_id").equals(("a", "id"));
    let selected = col("t", "id")
        .eq(setting_uuid("luminovia.time_id"))
        .and(own.clone().or(path().ne(SAVE)));
    Query::select()
        .columns(["id", "starts_at", "ends_at", "break_minutes"].map(|k| ("t", k)))
        // Preserve the retired item position without exposing the full timesheet.
        .expr_as(Expr::val(None::<String>).cast_as("jsonb"), "item")
        .expr_as(col("c", "id"), "claim_id")
        .expr_as(col("j", "id"), "job_id")
        .columns([("j", "title"), ("j", "time_zone")])
        .expr_as(col("p", "display_name"), "lecturer_name")
        .expr_as(own.clone(), "own")
        .columns(
            [
                "session_id",
                "lecturer_id",
                "note",
                "state",
                "version",
                "reviewed_by",
                "reviewed_at",
                "review_note",
                "created_at",
                "updated_at",
            ]
            .map(|k| ("t", k)),
        )
        .from_as(("private", "staff_time_actor"), "a")
        .join_as(
            InnerJoin,
            ("private", "teaching_timesheets"),
            "t",
            col("a", "review").or(own),
        )
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            col("s", "id").equals(("t", "session_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "id").equals(("s", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            col("j", "id").equals(("c", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id").equals(("t", "lecturer_id")),
        )
        .and_where(path().eq(LIST).or(selected))
        .take()
}
pub(super) fn history() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "timesheet_id",
                "actor_id",
                "action",
                "before_state",
                "after_state",
                "created_at",
            ]
            .map(|k| ("h", k)),
        )
        .from_as(("private", "teaching_timesheet_history"), "h")
        .join_as(
            InnerJoin,
            ("private", "staff_time_items"),
            "t",
            col("t", "id").equals(("h", "timesheet_id")),
        )
        .and_where(path().eq(HISTORY))
        .take()
}
pub(super) fn sessions() -> SelectStatement {
    let invoice = Query::select()
        .expr(1)
        .from(("public", "invoice_items"))
        .and_where(Expr::col("claim_id").equals(("c", "id")))
        .take();
    Query::select()
        .column(("s", "id"))
        .expr_as(col("c", "id"), "claim_id")
        .expr_as(col("j", "id"), "job_id")
        .columns([
            ("j", "title"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("j", "time_zone"),
        ])
        .expr_as(Expr::val(None::<bool>).cast_as("boolean"), "editable")
        .expr_as(Expr::exists(invoice), "invoiced")
        .from_as(("private", "staff_time_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            col("s", "lecturer_id")
                .equals(("a", "id"))
                .and(col("s", "released_at").is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "id")
                .equals(("s", "claim_id"))
                .and(col("c", "lecturer_id").equals(("a", "id")))
                .and(col("c", "status").eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            col("j", "id").equals(("c", "job_id")),
        )
        .take()
}
