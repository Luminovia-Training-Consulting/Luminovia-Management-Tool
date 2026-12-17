use super::finance;
use crate::commands::{Commands, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

// Only another person's correction may be proposed. Only the affected
// lecturer may respond, including when both roles are held by one actor.
fn claim(own: bool) -> Expr {
    let mine = Expr::col(("c", "mine"));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "case_claims"), "c")
            .and_where(Expr::col(("c", "id")).equals(("invoice_series_corrections", "claim_id")))
            .and_where(if own { mine } else { mine.not() })
            .take(),
    )
}

fn linked(view: &'static str, resource: (&'static str, &'static str)) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", view), "target")
            .and_where(Expr::col(("target", "id")).equals(resource))
            .take(),
    )
}

fn audit() -> Expr {
    let event = |target: &'static str, actions: [&'static str; 2]| {
        Expr::col(("audit_events", "action"))
            .is_in(actions)
            .and(linked(target, ("audit_events", "resource_id")))
    };
    let allowed = event(
        "series_write_exception",
        ["invoice.exception_approved", "invoice.exception_revoked"],
    )
    .or(event(
        "series_write_entry",
        ["invoice.series_approved", "invoice.series_revoked"],
    ))
    .or(event(
        "series_write_correction",
        [
            "invoice.series_correction_proposed",
            "invoice.series_correction_withdrawn",
        ],
    ))
    .or(event(
        "series_write_response",
        [
            "invoice.series_correction_acknowledged",
            "invoice.series_correction_disputed",
        ],
    ))
    .or(event(
        "series_write_repayment",
        [
            "invoice.series_repayment_recorded",
            "invoice.series_repayment_voided",
        ],
    ));
    Expr::col(("audit_events", "actor_id"))
        .eq(uid())
        .and(allowed)
}

pub(super) fn commands(access: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let actor = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "case_actor"))
            .take(),
    );
    let targets = [
        (
            "zone",
            "time_zone",
            "public.profiles",
            Expr::col("id").eq(uid()).and(finance()),
            "select",
        ),
        (
            "exception",
            "id,claim_id,contract_id,request_id,contract_version,basis,amount,currency,due_on,approved_by,approval_note,revoked_at,revoked_by,revocation_note",
            "private.invoice_exception_approvals",
            finance(),
            "select,insert(claim_id,contract_id,request_id,contract_version,basis,amount,currency,due_on,approved_by,approval_note),update(revoked_at,revoked_by,revocation_note)",
        ),
        (
            "entry",
            "id,claim_id,contract_id,contract_version,kind,currency,gross_amount,credit_amount,credited_payment_ids,due_on,basis,note,approved_by,client_id,revoked_at,revoked_by,revocation_note",
            "private.invoice_series_approvals",
            finance(),
            "select,insert(claim_id,contract_id,contract_version,kind,currency,gross_amount,credit_amount,credited_payment_ids,due_on,basis,note,approved_by,client_id),update(revoked_at,revoked_by,revocation_note)",
        ),
        (
            "correction",
            "id,claim_id,contract_id,contract_version,currency,reviewed_total,credited,credited_payment_ids,basis,due_on,note,proposed_by,client_id,withdrawn_at,withdrawn_by,withdrawal_note,accepted",
            "private.invoice_series_corrections",
            finance().and(claim(false)),
            "select,insert(claim_id,contract_id,contract_version,currency,reviewed_total,credited,credited_payment_ids,basis,due_on,note,proposed_by,client_id),update(withdrawn_at,withdrawn_by,withdrawal_note)",
        ),
        (
            "response",
            "id,claim_id,basis,credited_payment_ids,withdrawn_at,responded_at,accepted,dispute_note",
            "private.invoice_series_corrections",
            scalar_field("case_actor", "lecturer").and(claim(true)),
            "select,update(responded_at,accepted,dispute_note)",
        ),
        (
            "repayment",
            "id,correction_id,amount,received_on,reference,recorded_by,client_id,voided_at,voided_by,void_note",
            "private.invoice_series_repayments",
            linked(
                "series_write_correction",
                ("invoice_series_repayments", "correction_id"),
            ),
            "select,insert(correction_id,amount,received_on,reference,recorded_by,client_id),update(voided_at,voided_by,void_note)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit(),
            "insert",
        ),
    ];
    access.install_built("series_write_", actor, &targets)
}

#[test]
fn each_audit_pair_requires_its_own_writable_resource() {
    let sql = Query::select()
        .expr(audit())
        .to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(
        sql.matches(r#""target"."id" = "audit_events"."resource_id""#)
            .count(),
        5
    );
    assert_eq!(sql.matches("'invoice.").count(), 10);
    for target in ["exception", "entry", "correction", "response", "repayment"] {
        assert!(sql.contains(&format!("series_write_{target}")));
    }
}
