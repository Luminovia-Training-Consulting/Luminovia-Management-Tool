//! Optional website relations used during reader installation.
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, QueryBuilder};
use std::sync::LazyLock;

pub(super) fn empty_enquiries() -> String {
    Query::select()
        .expr_as(Expr::val(None::<String>).cast_as("uuid"), "id")
        .and_where(Expr::val(false))
        .to_string(PostgresQueryBuilder)
}

/// All callers expose the document as `d` and already have a WHERE clause.
/// Build the correlated predicate only once across the document projections.
pub(super) fn excluding_attachments(rows: &str) -> String {
    static GUARD: LazyLock<String> = LazyLock::new(|| {
        let attachments = Query::select()
            .expr(Expr::val(1))
            .from(("private", "website_enquiry_attachments"))
            .and_where(Expr::col("document_id").equals(("d", "id")))
            .take();
        let mut predicate = String::new();
        PostgresQueryBuilder.prepare_expr(&Expr::exists(attachments).not(), &mut predicate);
        predicate
    });
    format!("{rows} AND {}", GUARD.as_str())
}

#[test]
fn attachment_exclusion_is_correlated_to_the_current_document() {
    let predicate = excluding_attachments("");
    assert!(predicate.contains("NOT EXISTS"));
    assert!(predicate.contains(r#""private"."website_enquiry_attachments""#));
    assert!(predicate.contains(r#""document_id" = "d"."id""#));
}
