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
    assert!(sql.contains(r#""owner_id" = auth.uid()"#));
    assert!(sql.contains("application/pdf"));
    assert!(sql.contains(r#""sha256" IS NOT NULL"#));
    assert_eq!(
        sql.matches("create or replace view private.submission_lock_")
            .count(),
        6
    );
}
