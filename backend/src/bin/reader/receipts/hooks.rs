//! The offline installer may narrow a known pre-existing trigger. Unknown,
//! disabled and missing triggers must not be changed.
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};

fn installed(table: &str, name: &str, expected: String) -> SelectStatement {
    let definition = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid")));
    let original = Func::cust("pg_catalog.regexp_replace")
        .arg(definition)
        .arg(r" WHEN \(\(SESSION_USER <> '[a-z_][a-z0-9_]*'::name\)\)")
        .arg("");
    let known = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(
            Expr::col(("t", "tgrelid"))
                .eq(Expr::val(format!("private.{table}")).cast_as("regclass")),
        )
        .and_where(Expr::col(("t", "tgname")).eq(name.to_owned()))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(Expr::from(original).eq(expected))
        .take();
    Query::select()
        .expr_as(Expr::exists(known), "legacy_receipt")
        .take()
}

/// Existing Supabase callers still need the old hooks until their routes have
/// moved. Restrict each known hook to those callers. Never create a legacy
/// trigger on an installation that already removed it.
pub(crate) fn separate_writers(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    for (table, name, columns, handler) in [
        (
            "invoice_review_requests",
            "invoice_review_request_receipt",
            "status",
            "notify_invoice_review_request()",
        ),
        (
            "invoice_exception_approvals",
            "invoice_exception_decision_receipt",
            "revoked_at",
            "notify_invoice_exception_decision('invoice_exception')",
        ),
        (
            "invoice_series_approvals",
            "invoice_series_decision_receipt",
            "revoked_at",
            "notify_invoice_exception_decision('invoice_series')",
        ),
        (
            "invoice_series_corrections",
            "invoice_correction_inbox",
            "accepted, withdrawn_at",
            "notify_invoice_correction()",
        ),
        (
            "invoice_series_repayments",
            "invoice_correction_repayment_inbox",
            "voided_at",
            "notify_invoice_correction_repayment()",
        ),
    ] {
        let original = format!(
            "CREATE TRIGGER {name} AFTER INSERT OR UPDATE OF {columns} ON private.{table} FOR EACH ROW"
        );
        let action = format!("EXECUTE FUNCTION private.{handler}");
        let probe =
            installed(table, name, format!("{original} {action}")).to_string(PostgresQueryBuilder);
        writeln!(
            out,
            r#"{probe} \gset
\if :legacy_receipt
create or replace trigger {name} after insert or update of {columns} on private.{table}
    for each row when (session_user <> '{login}'::name) execute function private.{handler};
\endif"#
        )?;
    }
    Ok(())
}
