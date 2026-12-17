//! Company decision facts and the finance review scope.
use crate::commands::{path, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

pub(super) fn decision_target() -> SelectStatement {
    let billed = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "invoice_items"), "x")
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .take(),
    );
    let emergency = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "emergency_assignment_days"), "e")
            .and_where(Expr::col(("e", "source_claim_id")).equals(("c", "id")))
            .take(),
    );
    let owners = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_job_owners"), "o")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("o", "organisation_id")),
            )
            .and_where(Expr::col(("o", "job_id")).equals(("c", "job_id")))
            .take(),
    );
    let finance = finance();
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("c", "status"),
        ])
        .expr_as(Expr::col(("c", "lecturer_id")).eq(uid()), "own")
        .expr_as(billed, "billed")
        .expr_as(emergency, "emergency")
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.release_id")))
        .and_where(
            (path()
                .is_in([
                    "/rpc/decide_company_lecturer",
                    "/rpc/release_company_rejection",
                ])
                .and(owners))
            .or(path()
                .eq("/rpc/resolve_company_invoice_rejection")
                .and(finance)),
        )
        .take()
}

pub(super) fn decision_pending() -> SelectStatement {
    let finance = finance();
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("j", "title"),
            ("p", "display_name"),
            ("d", "decided_at"),
        ])
        .from_as(("private", "company_lecturer_decisions"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("d", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("d", "decision")).eq("review_required"))
        .and_where(finance)
        .take()
}

pub(super) fn decision_invoices() -> SelectStatement {
    let paid = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "payment_records"), "p")
            .and_where(Expr::col(("p", "invoice_id")).equals(("i", "id")))
            .and_where(Expr::col(("p", "voided_at")).is_null())
            .take(),
    );
    Query::select()
        .columns([
            ("x", "claim_id"),
            ("i", "id"),
            ("i", "number"),
            ("i", "status"),
            ("i", "created_at"),
            ("x", "active"),
        ])
        .expr_as(paid, "paid")
        .from_as(("public", "invoice_items"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "decision_pending"),
            "d",
            Expr::col(("d", "id")).equals(("x", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "id")).equals(("x", "invoice_id")),
        )
        .take()
}

pub(super) fn decision_sessions() -> SelectStatement {
    Query::select()
        .column(("s", "starts_at"))
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "decision_target"),
            "t",
            Expr::col(("t", "id")).equals(("s", "claim_id")),
        )
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take()
}

fn finance() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column("finance")
                .from(("private", "analytics_actor"))
                .take()
                .into(),
        ),
    )
}
