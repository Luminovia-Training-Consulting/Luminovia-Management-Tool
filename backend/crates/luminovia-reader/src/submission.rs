//! Lecturer-owned submissions. The current idempotency key limits insert
//! targets, including the subsequent item, credit and audit records.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

mod locks {
    //! Write lock views for invoice submission inputs.
    use crate::commands::{Commands, Definition, member, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    fn approval(route: &'static str) -> Expr {
        Expr::from(
            Query::select()
                .column("approval")
                .from(("private", "submission_actor"))
                .and_where(Expr::col("path").eq(route))
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let user = uid();
        let claim = member("claim_id", "submission_lock_claim", "id");
        let definitions: [Definition<Expr>; 6] = [
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(user.clone()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "claim",
                "id",
                "public.job_claims",
                Expr::col("lecturer_id").eq(user.clone()),
                "select,update(id)",
            ),
            (
                "exception",
                "id,claim_id",
                "private.invoice_exception_approvals",
                Expr::col("id")
                    .eq(approval("/rpc/submit_exception_invoice"))
                    .and(claim.clone()),
                "select,update(id)",
            ),
            (
                "series",
                "id,claim_id",
                "private.invoice_series_approvals",
                Expr::col("id")
                    .eq(approval("/rpc/submit_invoice_series_entry"))
                    .and(claim),
                "select,update(id)",
            ),
            (
                "pdf",
                "id",
                "public.documents",
                Expr::col("owner_id")
                    .eq(user.clone())
                    .and(Expr::col("deleted_at").is_null())
                    .and(Expr::col("scope").eq("personal"))
                    .and(Expr::col("kind").eq("invoice")),
                "select,update(id)",
            ),
            (
                "version",
                "id,document_id",
                "public.document_versions",
                Expr::col("id")
                    .eq(scalar_field("submission_actor", "version_id"))
                    .and(member("document_id", "submission_lock_pdf", "id"))
                    .and(Expr::col("status").eq("clean"))
                    .and(Expr::col("mime_type").eq("application/pdf"))
                    .and(Expr::col("sha256").is_not_null()),
                "select,update(id)",
            ),
        ];
        let scope = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "submission_actor"))
                .take(),
        );
        c.install_built("submission_lock_", scope, &definitions)
    }

    #[test]
    fn submission_lock_views_keep_approval_route_and_document_constraints() {
        let mut output = Vec::new();
        let mut commands = Commands::new(&mut output, Some("reader_fixture"));
        super::commands(&mut commands).unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("submission_lock_claim"));
        assert!(sql.contains("/rpc/submit_exception_invoice"));
        assert!(sql.contains("/rpc/submit_invoice_series_entry"));
        assert!(sql.contains(r#""owner_id" = (SELECT auth.uid())"#));
        assert!(sql.contains("application/pdf"));
        assert!(sql.contains(r#""sha256" IS NOT NULL"#));
        assert_eq!(
            sql.matches("create or replace view private.submission_lock_")
                .count(),
            6
        );
    }
}
mod reads {
    //! Typed submission actor, evidence, and previous invoice projections.
    use crate::commands::{path, setting_uuid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    pub(super) fn submission_actor() -> SelectStatement {
        Query::select()
            .column(("a", "id"))
            .expr_as(path(), "path")
            .expr_as(setting_uuid("luminovia.submission_client"), "client")
            .expr_as(setting_uuid("luminovia.submission_version"), "version_id")
            .expr_as(setting_uuid("luminovia.submission_approval"), "approval")
            .from_as(("private", "case_actor"), "a")
            .and_where(Expr::col(("a", "lecturer")))
            .and_where(path().is_in([
                "/rpc/submit_invoice",
                "/rpc/submit_exception_invoice",
                "/rpc/submit_invoice_series_entry",
            ]))
            .take()
    }

    pub(super) fn submission_evidence() -> SelectStatement {
        let customer_invoice = Expr::exists(
            one("private", "accounting_customer_invoices", "x")
                .and_where(Expr::col(("x", "document_version_id")).equals(("v", "id")))
                .take(),
        );
        let customer_credit = Expr::exists(
            one("private", "accounting_customer_credit_notes", "x")
                .and_where(Expr::col(("x", "document_version_id")).equals(("v", "id")))
                .take(),
        );
        Query::select()
            .expr_as(customer_invoice, "customer_invoice")
            .expr_as(customer_credit, "customer_credit")
            .expr_as(Expr::col(("i", "status")), "intake_status")
            .from_as(("private", "submission_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("a", "version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "owner_id")).equals(("a", "id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "company_invoice_intakes"),
                "i",
                Expr::col(("i", "document_version_id")).equals(("v", "id")),
            )
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq("invoice"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
            .and_where(Expr::col(("v", "sha256")).is_not_null())
            .take()
    }

    pub(super) fn submission_previous() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "number"),
                ("i", "issued_on"),
                ("i", "due_on"),
                ("i", "document_version_id"),
                ("i", "series_approval_id"),
                ("i", "exception_approval_id"),
            ])
            .from_as(("private", "submission_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "user_id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("i", "client_id")).equals(("a", "client"))),
            )
            .take()
    }

    pub(super) fn submission_items() -> SelectStatement {
        Query::select()
            .column(("x", "claim_id"))
            .from_as(("private", "submission_previous"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoice_items"),
                "x",
                Expr::col(("x", "invoice_id")).equals(("p", "id")),
            )
            .take()
    }

    #[test]
    fn submission_reads_keep_the_request_pins_and_document_fences() {
        use sea_query::PostgresQueryBuilder;
        let actor = submission_actor().to_string(PostgresQueryBuilder);
        let evidence = submission_evidence().to_string(PostgresQueryBuilder);
        let previous = submission_previous().to_string(PostgresQueryBuilder);
        let items = submission_items().to_string(PostgresQueryBuilder);
        for setting in [
            "submission_client",
            "submission_version",
            "submission_approval",
        ] {
            assert!(actor.contains(setting));
        }
        for path in [
            "submit_invoice",
            "submit_exception_invoice",
            "submit_invoice_series_entry",
        ] {
            assert!(actor.contains(path));
        }
        for fence in [
            "document_versions",
            "documents",
            "personal",
            "application/pdf",
            "sha256",
        ] {
            assert!(evidence.contains(fence), "missing evidence fence {fence}");
        }
        assert!(evidence.contains("customer_invoice") && evidence.contains("customer_credit"));
        assert!(evidence.contains(r#""i"."status" AS "intake_status""#));
        assert!(
            previous.contains("series_approval_id") && previous.contains("exception_approval_id")
        );
        assert!(items.contains("invoice_items") && items.contains("claim_id"));
    }
}
mod receipt {
    use crate::commands::path;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn exists(query: SelectStatement) -> Expr {
        Expr::exists(query)
    }

    pub(super) fn submission_receipt() -> SelectStatement {
        let fences = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "learning_file_fences"), "f")
                .and_where(Expr::col(("f", "id")).equals(("d", "id")))
                .take(),
        );
        Query::select()
            .columns([("e", "id")])
            .expr_as(Expr::col(("v", "id")), "version_id")
            .columns([
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "size_bytes"),
                ("v", "sha256"),
            ])
            .from_as(("private", "lecturer_expenses"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "expense_receipt_reservations"),
                "r",
                Expr::col(("r", "expense_id"))
                    .equals(("e", "id"))
                    .and(Expr::col(("e", "receipt_version_id")).equals(("r", "version_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("r", "version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id")).equals(("v", "document_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "case_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(path().eq("/rpc/expense_receipt_download"))
            .and_where(
                Expr::col(("a", "finance")).or(Expr::col(("a", "lecturer"))
                    .and(Expr::col(("e", "lecturer_id")).equals(("a", "id")))),
            )
            .and_where(Expr::col(("d", "kind")).eq("expense_receipt"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(fences.not())
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).equals(("r", "expected_sha256")))
            .and_where(Expr::col(("v", "scanner_version")).is_not_null())
            .take()
    }
}
mod review {
    use crate::commands::{path, setting_uuid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn approved(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, "id"))
            .equals(("i", field))
            .and(Expr::col((alias, "claim_id")).equals(("x", "claim_id")))
            .and(Expr::col((alias, "revoked_at")).is_null())
            .and(Expr::col(("c", "lecturer_id")).equals(("i", "user_id")))
    }

    pub(super) fn invoice_review_terms() -> SelectStatement {
        let reserved = Query::select()
            .expr(1)
            .from_as(("private", "invoice_series_approvals"), "a")
            .and_where(Expr::col(("a", "claim_id")).equals(("x", "claim_id")))
            .and_where(Expr::col(("a", "revoked_at")).is_null())
            .take();
        Query::select()
            .columns([("x", "claim_id"), ("x", "active"), ("x", "interim")])
            .expr_as(Expr::col(("c", "status")), "claim_status")
            .columns([
                ("i", "total_amount"),
                ("i", "currency"),
                ("i", "due_on"),
                ("i", "series_approval_id"),
                ("i", "exception_approval_id"),
                ("s", "kind"),
                ("s", "gross_amount"),
                ("s", "credit_amount"),
            ])
            .expr_as(Expr::col(("s", "currency")), "series_currency")
            .expr_as(Expr::col(("s", "due_on")), "series_due")
            .expr_as(Expr::col(("e", "amount")), "exception_amount")
            .expr_as(Expr::col(("e", "currency")), "exception_currency")
            .expr_as(Expr::col(("e", "due_on")), "exception_due")
            .expr_as(Expr::exists(reserved), "reserved")
            .from_as(("private", "analytics_actor"), "actor")
            .join_as(
                JoinType::CrossJoin,
                ("public", "invoices"),
                "i",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoice_items"),
                "x",
                Expr::col(("x", "invoice_id")).equals(("i", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("x", "claim_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "invoice_series_approvals"),
                "s",
                approved("s", "series_approval_id"),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "invoice_exception_approvals"),
                "e",
                approved("e", "exception_approval_id"),
            )
            .and_where(Expr::col(("actor", "finance")))
            .and_where(path().eq("/rpc/review_invoice"))
            .and_where(Expr::col(("i", "id")).eq(setting_uuid("luminovia.review_invoice")))
            .take()
    }

    #[test]
    fn invoice_review_correlates_each_approval_to_the_invoice_claim_and_owner() {
        let sql = invoice_review_terms().to_string(sea_query::PostgresQueryBuilder);
        assert_eq!(sql.matches("LEFT JOIN").count(), 2);
        assert_eq!(
            sql.matches(r#""c"."lecturer_id" = "i"."user_id""#).count(),
            2
        );
        assert_eq!(sql.matches("revoked_at").count(), 3);
        assert!(sql.contains("luminovia.review_invoice"));
        assert!(sql.contains(r#""actor"."finance""#));
    }
}
mod write {
    use crate::commands::{Commands, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Func, Query};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let permission = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "submission_actor"))
                .take(),
        );
        let invoice = Expr::col("user_id")
            .eq(uid())
            .and(Expr::col("client_id").eq(scalar_field("submission_actor", "client")))
            .and(member(
                "document_version_id",
                "submission_lock_version",
                "id",
            ))
            .and(
                path()
                    .eq("/rpc/submit_invoice")
                    .and(Expr::col("exception_approval_id").is_null())
                    .and(Expr::col("series_approval_id").is_null())
                    .or(
                        member("exception_approval_id", "submission_lock_exception", "id")
                            .and(Expr::col("series_approval_id").is_null()),
                    )
                    .or(member("series_approval_id", "submission_lock_series", "id")
                        .and(Expr::col("exception_approval_id").is_null())),
            );
        let items = member("invoice_id", "submission_previous", "id").and(member(
            "claim_id",
            "submission_lock_claim",
            "id",
        ));
        let payments = Query::select()
            .expr(Func::cust("unnest").arg(Expr::col("credited_payment_ids")))
            .from(("private", "series_approvals"))
            .and_where(Expr::col("mine"))
            .and_where(Expr::col("id").eq(scalar_field("submission_actor", "approval")))
            .take();
        let credits = Expr::col("invoice_id")
            .in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "submission_previous"))
                    .and_where(
                        Expr::col("series_approval_id")
                            .eq(scalar_field("submission_actor", "approval")),
                    )
                    .take(),
            )
            .and(Expr::col("payment_id").in_subquery(payments));
        let audit = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").eq("invoice.submitted"))
            .and(member("resource_id", "submission_previous", "id"));
        c.install_built(
        "submission_write_",
        permission,
        &[
            (
                "invoice",
                "id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,exception_approval_id,series_approval_id",
                "public.invoices",
                invoice,
                "select(id),insert(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,exception_approval_id,series_approval_id)",
            ),
            (
                "items",
                "invoice_id,claim_id,amendment_id,interim",
                "public.invoice_items",
                items,
                "insert",
            ),
            (
                "credits",
                "invoice_id,payment_id",
                "private.invoice_series_credits",
                credits,
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn submission_writes_preserve_path_locks_and_payment_array() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("reader_fixture"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for fragment in [
                "/rpc/submit_invoice",
                "submission_lock_version",
                "submission_lock_exception",
                "submission_lock_series",
                "unnest(\"credited_payment_ids\")",
                "invoice.submitted",
            ] {
                assert!(sql.contains(fragment), "missing {fragment}");
            }
            assert!(sql.contains("insert(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,exception_approval_id,series_approval_id)"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("submission_actor", reads::submission_actor()),
    built_view!("submission_evidence", reads::submission_evidence()),
    built_view!("invoice_review_terms", review::invoice_review_terms()),
    built_view!("submission_previous", reads::submission_previous()),
    built_view!("submission_items", reads::submission_items()),
    built_view!("submission_receipt", receipt::submission_receipt()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    locks::commands(c)?;
    write::commands(c)
}
