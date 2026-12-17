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
