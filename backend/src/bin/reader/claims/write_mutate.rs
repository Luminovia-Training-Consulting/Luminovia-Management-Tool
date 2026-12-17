use crate::commands::{Commands, member, path, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};
fn actor_route(routes: &[&str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "receivable_actor"))
            .and_where(Expr::col("route").is_in(routes.iter().copied()))
            .take(),
    )
}
fn route_field(field: &'static str, route: &'static str) -> Expr {
    Expr::from(
        Query::select()
            .column(field)
            .from(("private", "receivable_actor"))
            .and_where(Expr::col("route").eq(route))
            .take(),
    )
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "receivable_",
        actor_route(&[
            "/rpc/register_customer_invoice",
            "/rpc/register_customer_credit_note",
            "/rpc/submit_company_invoice_intake",
            "/rpc/review_company_invoice_intake",
        ]),
        &[
            (
                "jobs",
                "id",
                "public.jobs",
                member("id", "receivable_ledger", "job_id"),
                "select,update(id)",
            ),
            (
                "claims",
                "id",
                "public.job_claims",
                member("id", "receivable_ledger", "claim_id"),
                "select,update(id)",
            ),
            (
                "documents",
                "id",
                "public.documents",
                member("id", "receivable_proof", "id"),
                "select,update(id)",
            ),
            (
                "versions",
                "id",
                "public.document_versions",
                member("id", "receivable_proof", "version_id"),
                "select,update(id)",
            ),
            (
                "classify",
                "id,kind",
                "public.documents",
                member("id", "receivable_proof", "id")
                    .and(path().ne("/rpc/submit_company_invoice_intake")),
                "select,update(kind)",
            ),
        ],
    )?;
    c.install_built("receivable_", actor_route(&["/rpc/register_customer_invoice","/rpc/review_company_invoice_intake"]), &[
("new","id,organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256","private.accounting_customer_invoices",Expr::col("registered_by").eq(uid()).and(Expr::col("document_version_id").eq(scalar_field("receivable_actor","version_key"))),"select(id),insert(organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256)"),
("items","claim_id,invoice_id","private.accounting_customer_items",member("claim_id","receivable_ledger","claim_id").and(member("invoice_id","receivable_new","id")),"insert"),
])?;
    c.install_built(
        "receivable_",
        actor_route(&[
            "/rpc/submit_company_invoice_intake",
            "/rpc/review_company_invoice_intake",
        ]),
        &[
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").eq(scalar_field("receivable_actor", "org"))),
                "select,update(id)",
            ),
            (
                "membership",
                "organisation_id",
                "public.client_organisation_memberships",
                Expr::col("user_id").eq(uid()).and(
                    Expr::col("removed_at").is_null().and(
                        Expr::col("organisation_id")
                            .eq(route_field("org", "/rpc/submit_company_invoice_intake")),
                    ),
                ),
                "select,update(organisation_id)",
            ),
            (
                "submissions",
                "id,organisation_id,submitted_by,submission_key,submission_fingerprint,\
                number,issued_on,due_on,currency,total_amount,accepted_amount,difference_reason,\
                document_id,document_version_id",
                "private.company_invoice_intakes",
                Expr::col("submitted_by").eq(uid()).and(
                    Expr::col("organisation_id")
                        .eq(route_field("org", "/rpc/submit_company_invoice_intake")),
                ),
                "select,insert(organisation_id,submitted_by,submission_key,submission_fingerprint,\
                number,issued_on,due_on,currency,total_amount,accepted_amount,difference_reason,\
                document_id,document_version_id)",
            ),
            (
                "reserve",
                "claim_id,intake_id",
                "private.company_invoice_intake_claims",
                member("claim_id", "receivable_ledger", "claim_id").and(member(
                    "intake_id",
                    "receivable_submissions",
                    "id",
                )),
                "insert",
            ),
            (
                "review",
                "id,organisation_id,version,status,number,issued_on,due_on,currency,\
                total_amount,accepted_amount,document_id,document_version_id,reviewed_at,\
                reviewed_by,review_key,review_fingerprint,review_reason,invoice_id",
                "private.company_invoice_intakes",
                Expr::col("id").eq(route_field("key", "/rpc/review_company_invoice_intake")),
                "select,update(version,status,document_id,document_version_id,reviewed_at,\
                reviewed_by,review_key,review_fingerprint,review_reason,invoice_id)",
            ),
            (
                "release",
                "claim_id,intake_id",
                "private.company_invoice_intake_claims",
                Expr::col("intake_id").eq(route_field("key", "/rpc/review_company_invoice_intake")),
                "select,delete",
            ),
        ],
    )
}
