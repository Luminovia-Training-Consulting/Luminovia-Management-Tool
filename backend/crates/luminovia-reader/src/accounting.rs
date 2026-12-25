//! Invoice evidence is scoped by source and actor. Restrict company reads
//! even when the actor also has global financial privileges.
use super::Projection;
mod facts {
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    fn gross() -> Expr {
        Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column("gross")
                    .from(("private", "analytics_actor"))
                    .take()
                    .into(),
            ),
        )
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
    pub(super) fn register_candidates() -> SelectStatement {
        let item = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "accounting_customer_items"), "x")
            .and_where(Expr::col(("x", "claim_id")).equals(("l", "claim_id")))
            .take();
        Query::select()
            .columns([
                ("l", "claim_id"),
                ("l", "job_id"),
                ("j", "title"),
                ("l", "organisation_id"),
            ])
            .expr_as(Expr::col(("o", "name")), "organisation_name")
            .columns([
                ("l", "currency"),
                ("l", "gross_total_amount"),
                ("l", "accepted_at"),
                ("j", "capacity"),
            ])
            .from_as(("private", "claim_revenue_ledger"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("l", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("l", "organisation_id")),
            )
            .and_where(gross())
            .and_where(Expr::not(Expr::exists(item)))
            .take()
    }
    pub(super) fn register_staffing() -> SelectStatement {
        Query::select()
            .columns([
                ("l", "claim_id"),
                ("l", "job_id"),
                ("l", "accepted_at"),
                ("c", "status"),
            ])
            .expr_as(Expr::col(("x", "claim_id")), "billed")
            .from_as(("private", "claim_revenue_ledger"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("l", "claim_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "accounting_customer_items"),
                "x",
                Expr::col(("x", "claim_id")).equals(("l", "claim_id")),
            )
            .and_where(gross())
            .take()
    }
    pub(super) fn register_staffing_sessions() -> SelectStatement {
        Query::select()
            .columns(["claim_id", "starts_at", "released_at"])
            .from(("public", "assignment_sessions"))
            .and_where(gross())
            .take()
    }
    pub(super) fn register_released() -> SelectStatement {
        Query::select()
            .columns(["source_claim_id", "released_gross"])
            .from(("private", "emergency_assignment_days"))
            .and_where(gross())
            .take()
    }
    pub(super) fn journal_credits() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "reverses_id"),
                ("c", "invoice_id"),
                ("c", "created_at"),
                ("n", "currency"),
                ("n", "amount"),
                ("n", "reference"),
            ])
            .from_as(("private", "accounting_customer_credit_applications"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_credit_notes"),
                "n",
                Expr::col(("n", "id")).equals(("c", "credit_note_id")),
            )
            .and_where(gross())
            .take()
    }
    pub(super) fn journal_refunds() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "invoice_id"),
                ("r", "reverses_id"),
                ("r", "refunded_at"),
                ("r", "created_at"),
                ("i", "currency"),
                ("r", "amount"),
                ("r", "reference"),
            ])
            .expr_as(Expr::col(("previous", "reference")), "original_reference")
            .from_as(("private", "accounting_customer_refunds"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_invoices"),
                "i",
                Expr::col(("i", "id")).equals(("r", "invoice_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "accounting_customer_refunds"),
                "previous",
                Expr::col(("previous", "id"))
                    .equals(("r", "reverses_id"))
                    .and(Expr::col(("previous", "invoice_id")).equals(("r", "invoice_id"))),
            )
            .and_where(gross())
            .take()
    }
    pub(super) fn journal_repayments() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "correction_id"),
                ("r", "received_on"),
                ("r", "recorded_at"),
                ("r", "voided_at"),
                ("c", "currency"),
                ("r", "amount"),
                ("r", "reference"),
            ])
            .from_as(("private", "invoice_series_repayments"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "invoice_series_corrections"),
                "c",
                Expr::col(("c", "id")).equals(("r", "correction_id")),
            )
            .and_where(finance())
            .take()
    }
    pub(super) fn journal_expenses() -> SelectStatement {
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "claim_id"),
                ("e", "paid_on"),
                ("e", "currency"),
                ("e", "approved_amount"),
                ("e", "payment_reference"),
                ("c", "recorded_at"),
            ])
            .from_as(("private", "lecturer_expenses"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "lecturer_expense_commands"),
                "c",
                Expr::col(("c", "expense_id")).equals(("e", "id")).and(
                    Expr::col(("c", "command"))
                        .binary(PgBinOper::CastJsonField, 0)
                        .eq("reimburse"),
                ),
            )
            .and_where(finance())
            .and_where(Expr::col(("e", "state")).eq("reimbursed"))
            .take()
    }
}
mod register {
    use crate::commands::setting;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn register_snapshots() -> SelectStatement {
        Query::select()
            .columns([
                ("e", "id"),
                ("e", "source"),
                ("e", "invoice_ids"),
                ("e", "records"),
                ("e", "created_at"),
                ("e", "sha256"),
                ("e", "requires_gross"),
            ])
            .from_as(("private", "accounting_exports"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "analytics_actor"),
                "a",
                Expr::col(("a", "id")).equals(("e", "actor_id")),
            )
            .and_where(
                Expr::col(("e", "requires_gross"))
                    .eq(false)
                    .or(Expr::col(("a", "gross"))),
            )
            .and_where(
                Expr::col(("e", "source"))
                    .ne("lecturer_all")
                    .or(Expr::col(("a", "finance"))),
            )
            .take()
    }

    pub(super) fn register_lecturer() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "number"),
                ("i", "issued_on"),
                ("i", "due_on"),
                ("i", "currency"),
                ("i", "total_amount"),
                ("i", "status"),
                ("i", "created_at"),
                ("v", "document_id"),
            ])
            .expr_as(Expr::col(("v", "id")), "document_version_id")
            .expr_as(Expr::col(("v", "sha256")), "document_sha256")
            .from_as(("public", "invoices"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("i", "document_version_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "analytics_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                setting("luminovia.register_source")
                    .eq("own")
                    .and(Expr::col(("i", "user_id")).equals(("a", "id")))
                    .or(setting("luminovia.register_source")
                        .eq("lecturer_all")
                        .and(Expr::col(("a", "finance")))),
            )
            .take()
    }

    pub(super) fn register_lecturer_links() -> SelectStatement {
        Query::select()
            .columns([
                ("x", "invoice_id"),
                ("x", "claim_id"),
                ("x", "active"),
                ("c", "job_id"),
                ("j", "title"),
                ("customer", "customer_name"),
            ])
            .from_as(("public", "invoice_items"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "register_lecturer"),
                "i",
                Expr::col(("i", "id")).equals(("x", "invoice_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("x", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "jobs"),
                "customer",
                Expr::col(("customer", "id"))
                    .equals(("j", "id"))
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("private", "reader_customer_jobs"), "x")
                            .and_where(Expr::col(("x", "id")).equals(("j", "id")))
                            .take(),
                    )),
            )
            .take()
    }

    pub(super) fn register_lecturer_paid() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "invoice_id"),
                ("p", "id"),
                ("p", "amount"),
                ("p", "currency"),
                ("p", "paid_at"),
                ("p", "reference"),
                ("p", "voided_at"),
                ("p", "void_reason"),
                ("p", "created_at"),
            ])
            .from_as(("public", "payment_records"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "register_lecturer"),
                "i",
                Expr::col(("i", "id")).equals(("p", "invoice_id")),
            )
            .take()
    }

    pub(super) fn register_customer() -> SelectStatement {
        let privileged = Query::select()
            .expr_as(
                Expr::col(("i", "accepted_charge_total"))
                    .cast_as("text")
                    .cast_as("numeric"),
                "accepted_charge_total",
            )
            .column(("i", "difference_reason"))
            .column(("i", "claim_references"))
            .and_where(Expr::col(("a", "gross")))
            .and_where(setting("luminovia.register_source").eq("customer"))
            .take();
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "number"),
                ("i", "issued_on"),
                ("i", "due_on"),
                ("i", "currency"),
                ("i", "total_amount"),
                ("i", "created_at"),
                ("i", "document_id"),
                ("i", "document_version_id"),
                ("i", "document_sha256"),
                ("i", "organisation_id"),
            ])
            .expr_as(Expr::col(("o", "name")), "organisation_name")
            .expr_as(
                Expr::col(("privileged_fields", "accepted_charge_total")),
                "accepted_charge_total",
            )
            .columns([
                ("privileged_fields", "difference_reason"),
                ("privileged_fields", "claim_references"),
            ])
            .from_as(("private", "accounting_customer_invoices"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("i", "organisation_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "analytics_actor"),
                "a",
                Expr::val(true),
            )
            .join_lateral(
                JoinType::LeftJoin,
                privileged,
                "privileged_fields",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("i", "organisation_id")),
            )
            .and_where(
                setting("luminovia.register_source")
                    .eq("company")
                    .and(Expr::col(("m", "organisation_id")).is_not_null())
                    .or(setting("luminovia.register_source").eq("customer").and(
                        Expr::col(("a", "gross"))
                            .or(Expr::col(("m", "organisation_id")).is_not_null()),
                    )),
            )
            .take()
    }

    pub(super) fn register_customer_links() -> SelectStatement {
        let claim_references = Expr::col(("i", "claim_references"));
        let series = sea_query::TableRef::FunctionCall(
            Func::cust("pg_catalog.generate_series")
                .arg(1)
                .arg(Func::cust("pg_catalog.jsonb_array_length").arg(claim_references.clone())),
            "r".into(),
        );
        let item = claim_references.binary(PgBinOper::GetJsonField, Expr::col(("r", "r")).sub(1));
        let visible = Query::select()
            .expr_as(
                item.clone().binary(PgBinOper::CastJsonField, "claim_id"),
                "claim_id",
            )
            .and_where(Expr::col(("c", "claim_references")).is_not_null())
            .take();
        Query::select()
            .expr_as(Expr::col(("i", "id")), "invoice_id")
            .expr_as(Expr::col(("r", "r")).cast_as("bigint"), "pos")
            .expr_as(
                item.clone().binary(PgBinOper::CastJsonField, "job_id"),
                "job_id",
            )
            .expr_as(item.binary(PgBinOper::CastJsonField, "title"), "title")
            .column(("visible", "claim_id"))
            .from_as(("private", "accounting_customer_invoices"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "register_customer"),
                "c",
                Expr::col(("c", "id")).equals(("i", "id")),
            )
            .cross_join(series)
            .join_lateral(JoinType::LeftJoin, visible, "visible", Expr::val(true))
            .take()
    }

    pub(super) fn register_customer_paid() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "invoice_id"),
                ("p", "id"),
                ("p", "amount"),
                ("i", "currency"),
                ("p", "paid_at"),
                ("p", "reference"),
                ("p", "reverses_id"),
                ("p", "created_at"),
            ])
            .from_as(("private", "accounting_customer_payments"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "register_customer"),
                "i",
                Expr::col(("i", "id")).equals(("p", "invoice_id")),
            )
            .take()
    }

    pub(super) fn register_notes() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "invoice_id"),
                ("c", "id"),
                ("c", "reference"),
                ("c", "issued_on"),
                ("c", "currency"),
                ("c", "amount"),
                ("c", "reason"),
                ("c", "document_id"),
                ("c", "document_version_id"),
                ("c", "document_sha256"),
                ("c", "created_at"),
            ])
            .from_as(("private", "accounting_customer_credit_notes"), "c")
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "analytics_actor"))
                    .and_where(Expr::col("gross"))
                    .take(),
            ))
            .take()
    }
}
mod write {
    use crate::commands::{Commands, member, path, scalar_field, setting, uid};
    use sea_query::{Expr, ExprTrait, Query};
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "register_write_",
            path().eq("/rpc/create_accounting_export").and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "analytics_actor"))
                    .take(),
            )),
            &[
                (
                    "account",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "lecturer",
                    "id",
                    "public.invoices",
                    member("id", "register_lecturer", "id"),
                    "select,update(id)",
                ),
                (
                    "customer",
                    "id",
                    "private.accounting_customer_invoices",
                    member("id", "register_customer", "id"),
                    "select,update(id)",
                ),
                (
                    "snapshots",
                    "id,actor_id,source,requires_gross,invoice_ids,records,sha256",
                    "private.accounting_exports",
                    Expr::col("actor_id").eq(uid()).and(
                        Expr::col("source")
                            .eq(setting("luminovia.register_source"))
                            .and(
                                Expr::col("requires_gross")
                                    .not()
                                    .or(scalar_field("analytics_actor", "gross")),
                            ),
                    ),
                    "select(id),insert(actor_id,source,requires_gross,invoice_ids,records,sha256)",
                ),
                (
                    "operations",
                    "actor_id,request_id,payload,result",
                    "private.accounting_operations",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id").eq(uid()).and(
                        Expr::col("action")
                            .eq("accounting.export_created")
                            .and(member("resource_id", "register_snapshots", "id")),
                    ),
                    "insert",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("register_candidates", facts::register_candidates()),
    built_view!("register_staffing", facts::register_staffing()),
    built_view!(
        "register_staffing_sessions",
        facts::register_staffing_sessions()
    ),
    built_view!("register_released", facts::register_released()),
    built_view!("journal_credits", facts::journal_credits()),
    built_view!("journal_refunds", facts::journal_refunds()),
    built_view!("journal_repayments", facts::journal_repayments()),
    built_view!("journal_expenses", facts::journal_expenses()),
    built_view!("register_snapshots", register::register_snapshots()),
    built_view!("register_lecturer", register::register_lecturer()),
    built_view!(
        "register_lecturer_links",
        register::register_lecturer_links()
    ),
    built_view!("register_lecturer_paid", register::register_lecturer_paid()),
    built_view!("register_customer", register::register_customer()),
    built_view!(
        "register_customer_links",
        register::register_customer_links()
    ),
    built_view!("register_customer_paid", register::register_customer_paid()),
    built_view!("register_notes", register::register_notes()),
];

pub(super) fn commands(
    c: &mut crate::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}
