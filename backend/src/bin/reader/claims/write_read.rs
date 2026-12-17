use crate::commands::{Commands, member, uid};
use sea_query::{Expr, ExprTrait, Query};

fn actor_gate(routes: &[&str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "receivable_actor"))
            .and_where(Expr::col("route").is_not_in(routes.iter().copied()))
            .take(),
    )
}

fn actor_key(routes: &[&str]) -> Expr {
    Expr::from(
        Query::select()
            .column("key")
            .from(("private", "receivable_actor"))
            .and_where(Expr::col("route").is_in(routes.iter().copied()))
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "receivable_",
        actor_gate(&[
            "/rpc/accounting_customer_claims",
            "/rpc/company_invoice_intake_candidates",
            "/rpc/company_invoice_intake_candidates_page",
            "/rpc/company_invoice_intakes",
        ]),
        &[
            (
                "actor_lock",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").is_in([
                        "accounting.customer_invoice_registered",
                        "accounting.customer_credit_note_registered",
                        "accounting.customer_credit_note_applied",
                        "accounting.customer_credit_application_reversed",
                        "accounting.customer_payment_recorded",
                        "accounting.customer_payment_reversed",
                        "accounting.customer_refund_recorded",
                        "accounting.customer_refund_reversed",
                        "accounting.company_invoice_submitted",
                        "accounting.company_invoice_approved",
                        "accounting.company_invoice_rejected",
                    ])),
                "insert",
            ),
        ],
    )?;

    c.install_built(
        "receivable_",
        actor_gate(&[
            "/rpc/accounting_customer_claims",
            "/rpc/company_invoice_intake_candidates",
            "/rpc/company_invoice_intake_candidates_page",
            "/rpc/company_invoice_intakes",
            "/rpc/submit_company_invoice_intake",
        ]),
        &[
            (
                "operations",
                "actor_id,request_id,payload,result",
                "private.accounting_operations",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
            (
                "invoice_lock",
                "id,organisation_id,total_amount,currency,issued_on",
                "private.accounting_customer_invoices",
                Expr::col("id").eq(Expr::from(
                    Query::select()
                        .column("key")
                        .from(("private", "receivable_actor"))
                        .and_where(Expr::col("gross"))
                        .take(),
                )),
                "select,update(id)",
            ),
            (
                "notes",
                "id,invoice_id,amount",
                "private.accounting_customer_credit_notes",
                member("invoice_id", "receivable_invoice_lock", "id"),
                "select",
            ),
        ],
    )?;

    c.install_built(
        "receivable_",
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "receivable_actor"))
                .and_where(Expr::col("gross"))
                .take(),
        ),
        &[
            (
                "payments",
                "id,invoice_id,amount,paid_at,reference,reverses_id,recorded_by",
                "private.accounting_customer_payments",
                Expr::col("recorded_by").eq(uid()).and(
                    Expr::col("invoice_id").eq(actor_key(&[
                        "/rpc/record_customer_invoice_payment",
                        "/rpc/reverse_customer_invoice_payment",
                    ])),
                ),
                "select,insert(invoice_id,amount,paid_at,reference,reverses_id,recorded_by)",
            ),
            (
                "refunds",
                "id,invoice_id,amount,refunded_at,reference,reverses_id,recorded_by",
                "private.accounting_customer_refunds",
                Expr::col("recorded_by").eq(uid()).and(
                    Expr::col("invoice_id").eq(actor_key(&[
                        "/rpc/record_customer_invoice_refund",
                        "/rpc/reverse_customer_invoice_refund",
                    ])),
                ),
                "select,insert(invoice_id,amount,refunded_at,reference,reverses_id,recorded_by)",
            ),
            (
                "applications",
                "id,invoice_id,credit_note_id,reverses_id,reason,recorded_by",
                "private.accounting_customer_credit_applications",
                Expr::col("recorded_by").eq(uid()).and(
                    Expr::col("invoice_id").eq(actor_key(&[
                        "/rpc/apply_customer_invoice_credit_note",
                        "/rpc/reverse_customer_invoice_credit_note",
                    ])),
                ).and(member("credit_note_id","receivable_notes","id")),
                "select,insert(invoice_id,credit_note_id,reverses_id,reason,recorded_by)",
            ),
            (
                "credit",
                "id,invoice_id,organisation_id,registered_by,reference,issued_on,currency,amount,reason,document_id,document_version_id,document_sha256",
                "private.accounting_customer_credit_notes",
                Expr::col("registered_by").eq(uid()).and(
                    Expr::tuple([Expr::col("invoice_id"), Expr::col("document_version_id")])
                        .in_subquery(Query::select()
                            .columns(["key", "version_key"])
                            .from(("private", "receivable_actor"))
                            .and_where(Expr::col("route").eq("/rpc/register_customer_credit_note"))
                            .take()),
                ),
                "select(id),insert(invoice_id,organisation_id,registered_by,reference,issued_on,currency,amount,reason,document_id,document_version_id,document_sha256)",
            ),
        ],
    )
}
