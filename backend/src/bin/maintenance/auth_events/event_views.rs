use super::EVENTS;
use sea_query::{
    BinOper, Expr, ExprTrait, Func, Query, SelectStatement, extension::postgres::PgBinOper,
};

use crate::maintenance::scheduler;
pub(super) fn source_entry() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("auth", "audit_log_entries"), "a")
            .and_where(Expr::col(("a", "id")).equals(("s", "id")))
            .take(),
    )
}

pub(super) fn source_has_receipt() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("portal_auth_events", "receipts"), "s")
            .and_where(Expr::col(("s", "id")).equals(("a", "id")))
            .take(),
    )
}

pub(super) fn source_lock() -> SelectStatement {
    Query::select()
        .distinct()
        .expr_as(Expr::val(true), "lock_only")
        .from(("auth", "audit_log_entries"))
        .and_where(Expr::val(false))
        .take()
}

pub(super) fn pending(gate: Expr) -> SelectStatement {
    let payload = |field| Expr::col(("a", "payload")).binary(PgBinOper::CastJsonField, field);
    let canonical = |expr: Expr| expr.binary(BinOper::Custom("COLLATE"), Expr::col("C"));
    let action = payload("action");
    let actor = payload("actor_id");
    let action_valid = canonical(action.clone()).is_in(EVENTS.iter().map(|(tag, _, _)| *tag));
    let actor_valid = canonical(action.clone())
        .is_in(
            EVENTS
                .iter()
                .filter(|(_, _, actor)| *actor)
                .map(|(tag, _, _)| *tag),
        )
        .and(canonical(actor.clone()).binary(
            PgBinOper::Regex,
            r"^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$",
        ));
    Query::select()
        .column(("a", "id"))
        .expr_as(Expr::case(action_valid, action), "tag")
        .expr_as(Expr::case(actor_valid, actor), "actor")
        .expr_as(Expr::col(("a", "created_at")), "occurred")
        .from_as(("auth", "audit_log_entries"), "a")
        .and_where(gate)
        .and_where(scheduler::ready("portal_auth_events"))
        .and_where(source_has_receipt().not())
        .take()
}

pub(super) fn acknowledge(gate: Expr) -> SelectStatement {
    Query::select()
        .column(("s", "id"))
        .from_as(("portal_auth_events", "receipts"), "s")
        .and_where(gate)
        .and_where(scheduler::ready("portal_auth_events"))
        .and_where(source_entry())
        .take()
}

pub(super) fn orphans() -> SelectStatement {
    Query::select()
        .column(("s", "id"))
        .from_as(("portal_auth_events", "receipts"), "s")
        .and_where(scheduler::ready("portal_auth_events"))
        .and_where(source_entry().not())
        .take()
}

pub(super) fn journal(gate: Expr) -> SelectStatement {
    let labels = EVENTS.iter().map(|(_, label, _)| *label);
    let anonymous = EVENTS
        .iter()
        .filter(|(_, _, actor)| !*actor)
        .map(|(_, label, _)| *label);
    Query::select()
        .columns(["actor_id", "action", "created_at"])
        .from(("private", "administration_activity"))
        .and_where(gate)
        .and_where(scheduler::ready("portal_auth_events"))
        .and_where(Expr::col("action").is_in(labels))
        .and_where(
            Expr::col("actor_id")
                .is_null()
                .or(Expr::col("action").is_not_in(anonymous)),
        )
        .and_where(Expr::col("created_at").lte(Func::cust("pg_catalog.clock_timestamp")))
        .take()
}
