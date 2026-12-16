//! Shared route and event metadata for native accounting deliveries.
pub struct Source {
    pub name: &'static str,
    pub table: &'static str,
    pub record: &'static str,
    pub reverse: Option<&'static str>,
    pub route: &'static str,
    pub alternate: &'static str,
}
pub const INVOICE: Source = Source {
    name: "invoice",
    table: "private.accounting_customer_invoices",

    record: "invoice.registered",
    reverse: None,
    route: "/rpc/register_customer_invoice",
    alternate: "/rpc/review_company_invoice_intake",
};
pub const CREDIT: Source = Source {
    name: "credit",
    table: "private.accounting_customer_credit_applications",

    record: "credit_note.applied",
    reverse: Some("credit_note.reversed"),
    route: "/rpc/apply_customer_invoice_credit_note",
    alternate: "/rpc/reverse_customer_invoice_credit_note",
};
pub const PAYMENT: Source = Source {
    name: "payment",
    table: "private.accounting_customer_payments",

    record: "payment.recorded",
    reverse: Some("payment.reversed"),
    route: "/rpc/record_customer_invoice_payment",
    alternate: "/rpc/reverse_customer_invoice_payment",
};
pub const REFUND: Source = Source {
    name: "refund",
    table: "private.accounting_customer_refunds",

    record: "refund.recorded",
    reverse: Some("refund.reversed"),
    route: "/rpc/record_customer_invoice_refund",
    alternate: "/rpc/reverse_customer_invoice_refund",
};
