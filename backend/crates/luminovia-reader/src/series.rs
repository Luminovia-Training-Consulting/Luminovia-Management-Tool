//! Scope financial evidence by claim before resolving payments or approvals.
use super::{
    Projection,
    commands::{Commands, scalar_field},
};
use sea_query::Expr;
use std::io::{self, Write};

mod read {
    use super::finance;
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    fn amendments(query: &mut SelectStatement) -> SelectStatement {
        query
            .join_as(
                LeftJoin,
                ("private", "assignment_amendments"),
                "m",
                Expr::col(("m", "claim_id")).equals(("c", "id")),
            )
            .take()
    }
    pub(super) fn versions() -> SelectStatement {
        amendments(
            Query::select()
                .columns([("c", "id"), ("c", "mine"), ("m", "version")])
                .from_as(("private", "case_claims"), "c"),
        )
    }
    pub(super) fn terms() -> SelectStatement {
        amendments(
            Query::select()
                .columns([
                    ("c", "id"),
                    ("c", "title"),
                    ("c", "status"),
                    ("c", "currency"),
                    ("c", "mine"),
                    ("c", "total_amount"),
                    ("c", "invoiced"),
                    ("source", "contract_id"),
                    ("source", "created_at"),
                    ("m", "version"),
                ])
                .expr_as(Expr::col(("m", "id")), "amendment")
                .expr_as(
                    Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, "total_amount"),
                    "amended",
                )
                .column(("c", "company_internal"))
                .from_as(("private", "case_claims"), "c")
                .join_as(
                    InnerJoin,
                    ("public", "job_claims"),
                    "source",
                    Expr::col(("source", "id")).equals(("c", "id")),
                ),
        )
    }

    pub(super) fn contracts() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("c", "id")), "claim_id")
            .columns([
                ("a", "id"),
                ("a", "version"),
                ("a", "kind"),
                ("a", "effective_from"),
                ("a", "expires_at"),
                ("a", "revoked_at"),
            ])
            .from_as(("private", "case_claims"), "c")
            .join_as(
                InnerJoin,
                ("public", "contracts"),
                "a",
                Expr::col(("a", "user_id")).equals(("c", "lecturer_id")),
            )
            .and_where(Expr::col(("a", "document_version_id")).is_not_null())
            .and_where(Expr::col(("a", "status")).ne("draft"))
            .and_where(finance())
            .take()
    }

    fn evidence<const N: usize>(table: &'static str, fields: [&'static str; N]) -> SelectStatement {
        Query::select()
            .columns(fields.map(|name| ("a", name)))
            .column(("c", "mine"))
            .from_as(("private", table), "a")
            .join_as(
                InnerJoin,
                ("private", "case_claims"),
                "c",
                Expr::col(("c", "id")).equals(("a", "claim_id")),
            )
            .take()
    }

    pub(super) fn exceptions() -> SelectStatement {
        evidence(
            "invoice_exception_approvals",
            [
                "id",
                "claim_id",
                "amount",
                "due_on",
                "contract_version",
                "currency",
                "approved_at",
                "basis",
                "revoked_at",
            ],
        )
    }
    pub(super) fn approvals() -> SelectStatement {
        evidence(
            "invoice_series_approvals",
            [
                "id",
                "claim_id",
                "currency",
                "kind",
                "contract_version",
                "gross_amount",
                "credit_amount",
                "due_on",
                "approved_at",
                "note",
                "basis",
                "credited_payment_ids",
                "revoked_at",
            ],
        )
    }
    pub(super) fn corrections() -> SelectStatement {
        evidence(
            "invoice_series_corrections",
            [
                "id",
                "claim_id",
                "currency",
                "contract_version",
                "reviewed_total",
                "credited",
                "due_on",
                "note",
                "proposed_at",
                "responded_at",
                "dispute_note",
                "withdrawn_at",
                "withdrawal_note",
                "accepted",
                "basis",
                "credited_payment_ids",
            ],
        )
    }
    pub(super) fn repayments() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "correction_id"),
                ("r", "id"),
                ("r", "amount"),
                ("r", "received_on"),
                ("r", "reference"),
                ("r", "recorded_at"),
                ("r", "voided_at"),
                ("r", "void_note"),
            ])
            .from_as(("private", "invoice_series_repayments"), "r")
            .join_as(
                InnerJoin,
                ("private", "series_corrections"),
                "a",
                Expr::col(("a", "id")).equals(("r", "correction_id")),
            )
            .take()
    }

    fn lines() -> SelectStatement {
        Query::select()
            .column(("item", "claim_id"))
            .from_as(("public", "invoice_items"), "item")
            .join_as(
                InnerJoin,
                ("private", "case_claims"),
                "c",
                Expr::col(("c", "id")).equals(("item", "claim_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id")).equals(("item", "invoice_id")),
            )
            .take()
    }
    pub(super) fn items() -> SelectStatement {
        lines()
            .columns([
                ("item", "interim"),
                ("i", "id"),
                ("i", "status"),
                ("i", "number"),
                ("i", "series_approval_id"),
            ])
            .and_where(Expr::col(("item", "active")))
            .take()
    }

    // Payment history retains inactive lines and voided payments as evidence.
    pub(super) fn payments() -> SelectStatement {
        lines()
            .columns([
                ("p", "id"),
                ("p", "invoice_id"),
                ("i", "number"),
                ("p", "amount"),
                ("p", "paid_at"),
                ("p", "voided_at"),
                ("item", "active"),
                ("item", "interim"),
            ])
            .join_as(
                InnerJoin,
                ("public", "payment_records"),
                "p",
                Expr::col(("p", "invoice_id")).equals(("i", "id")),
            )
            .take()
    }

    #[test]
    fn inactive_lines_are_retained_only_for_payment_history() {
        use sea_query::PostgresQueryBuilder;
        let history = payments().to_string(PostgresQueryBuilder);
        assert!(history.contains(r#""p"."voided_at""#));
        assert!(!history.contains("WHERE"));
        assert!(
            items()
                .to_string(PostgresQueryBuilder)
                .contains(r#"WHERE "item"."active""#)
        );
    }
}
mod write {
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
                .and_where(
                    Expr::col(("c", "id")).equals(("invoice_series_corrections", "claim_id")),
                )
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
}
fn finance() -> Expr {
    scalar_field("case_actor", "finance")
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("series_versions", read::versions()),
    built_view!("series_terms", read::terms()),
    built_view!("series_contracts", read::contracts()),
    built_view!("series_exceptions", read::exceptions()),
    built_view!("series_approvals", read::approvals()),
    built_view!("series_corrections", read::corrections()),
    built_view!("series_repayments", read::repayments()),
    built_view!("series_items", read::items()),
    built_view!("series_payments", read::payments()),
];

pub(super) fn commands(access: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(access)
}
