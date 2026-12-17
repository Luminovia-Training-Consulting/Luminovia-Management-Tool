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
