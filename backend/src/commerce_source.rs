//! Single source for the bound command text used by the writer and the
//! offline installer. A changed statement never matches an old trigger guard.
pub struct Source {
    pub name: &'static str,
    pub table: &'static str,
    pub query: &'static str,
    pub record: &'static str,
    pub reverse: Option<&'static str>,
    pub route: &'static str,
    pub alternate: &'static str,
}
pub const INVOICE:Source=Source{
 name:"invoice",table:"private.accounting_customer_invoices",
 query:"insert into private.receivable_new(organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256)
 values($1::text::uuid,auth.uid(),$2,$3::text::date,$4::text::date,$5,$6::text::numeric,$7::text::numeric,$8,$9::text::jsonb,$10::text::uuid,$11::text::uuid,$12) returning id::text",
 record:"invoice.registered",reverse:None,route:"/rpc/register_customer_invoice",alternate:"/rpc/review_company_invoice_intake",
};
pub const CREDIT: Source = Source {
    name: "credit",
    table: "private.accounting_customer_credit_applications",
    query: "insert into private.receivable_applications(invoice_id,credit_note_id,reverses_id,reason,recorded_by) values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,auth.uid()) returning id::text",
    record: "credit_note.applied",
    reverse: Some("credit_note.reversed"),
    route: "/rpc/apply_customer_invoice_credit_note",
    alternate: "/rpc/reverse_customer_invoice_credit_note",
};
pub const PAYMENT: Source = Source {
    name: "payment",
    table: "private.accounting_customer_payments",
    query: "insert into private.receivable_payments(invoice_id,amount,paid_at,reference,reverses_id,recorded_by) values($1::text::uuid,$2::text::numeric,coalesce($3::text::timestamptz,clock_timestamp()),$4,$5::text::uuid,auth.uid()) returning id::text",
    record: "payment.recorded",
    reverse: Some("payment.reversed"),
    route: "/rpc/record_customer_invoice_payment",
    alternate: "/rpc/reverse_customer_invoice_payment",
};
pub const REFUND: Source = Source {
    name: "refund",
    table: "private.accounting_customer_refunds",
    query: "insert into private.receivable_refunds(invoice_id,amount,refunded_at,reference,reverses_id,recorded_by) values($1::text::uuid,$2::text::numeric,$3::text::timestamptz,$4,$5::text::uuid,auth.uid()) returning id::text",
    record: "refund.recorded",
    reverse: Some("refund.reversed"),
    route: "/rpc/record_customer_invoice_refund",
    alternate: "/rpc/reverse_customer_invoice_refund",
};
