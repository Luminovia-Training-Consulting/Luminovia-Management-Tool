use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn receivable_numbers() -> SelectStatement {
    Query::select()
        .column(("i", "number"))
        .from_as(("private", "accounting_customer_invoices"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("private", "receivable_actor"),
            "a",
            Expr::col(("a", "org")).equals(("i", "organisation_id")),
        )
        .and_where(Expr::col(("a", "route")).eq("/rpc/submit_company_invoice_intake"))
        .take()
}
pub(super) fn receivable_original() -> SelectStatement {
    Query::select()
        .column(("i", "document_sha256"))
        .from_as(("private", "accounting_customer_invoices"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("private", "accounting_customer_invoices"),
            "x",
            Expr::col(("x", "organisation_id")).equals(("i", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "receivable_actor"),
            "a",
            Expr::col(("a", "key")).equals(("x", "id")),
        )
        .and_where(Expr::col(("a", "route")).eq("/rpc/register_customer_credit_note"))
        .take()
}
pub(super) fn receivable_proof() -> SelectStatement {
    let anti = |schema: &'static str,
                table: &'static str,
                alias: &'static str,
                field: &'static str,
                outer: Expr| {
        Expr::not(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as((schema, table), alias)
                .and_where(Expr::col((alias, field)).eq(outer))
                .take(),
        ))
    };
    let single_version = Expr::not(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "u")
            .and_where(Expr::col(("u", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("u", "id")).ne(Expr::col(("v", "id"))))
            .take(),
    ));
    let intake = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_invoice_intakes"), "i")
        .and_where(Expr::col(("i", "id")).equals(("a", "key")))
        .and_where(Expr::col(("i", "status")).eq("approving"))
        .and_where(Expr::col(("i", "document_id")).equals(("d", "id")))
        .and_where(Expr::col(("i", "document_version_id")).equals(("v", "id")))
        .take();
    let credit_note = Expr::col(("a", "route")).eq("/rpc/register_customer_credit_note");
    // A credit note cannot reuse another workflow's supporting document.
    let unlinked = [
        ("public", "invoices", "document_version_id"),
        ("public", "contracts", "document_version_id"),
        ("private", "qualification_evidence", "document_version_id"),
        ("private", "course_exam_documents", "version_id"),
        ("private", "course_attendance_evidence", "version_id"),
    ]
    .into_iter()
    .fold(
        anti(
            "public",
            "messages",
            "m",
            "document_id",
            Expr::col(("d", "id")),
        ),
        |allowed, (schema, table, field)| {
            allowed.and(anti(
                schema,
                table,
                "related",
                field,
                Expr::col(("v", "id")),
            ))
        },
    );
    Query::select()
        .columns([("d", "id")])
        .expr_as(Expr::col(("v", "id")), "version_id")
        .column(("v", "sha256"))
        .from_as(("private", "receivable_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("a", "version_key")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("d", "unfenced")).eq(true)),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "meta",
            Expr::col(("meta", "id")).equals(("d", "id")),
        )
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(single_version)
        .and_where(anti(
            "private",
            "course_resources",
            "x",
            "version_id",
            Expr::col(("v", "id")),
        ))
        .and_where(anti(
            "private",
            "wiki_revision_attachments",
            "x",
            "version_id",
            Expr::col(("v", "id")),
        ))
        .and_where(
            Expr::col(("a", "route"))
                .eq("/rpc/review_company_invoice_intake")
                .and(Expr::exists(intake))
                .or(Expr::col(("a", "route"))
                    .is_in([
                        "/rpc/register_customer_invoice",
                        "/rpc/register_customer_credit_note",
                        "/rpc/submit_company_invoice_intake",
                    ])
                    .and(Expr::col(("d", "owner_id")).equals(("a", "id")))
                    .and(Expr::col(("d", "uploaded_by")).equals(("a", "id")))),
        )
        .and_where(
            Expr::not(credit_note).or(Expr::col(("v", "uploaded_by"))
                .equals(("a", "id"))
                .and(Expr::col(("meta", "mime_type")).eq("application/pdf"))
                .and(unlinked)),
        )
        .take()
}
