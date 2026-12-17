use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn evidence_row(
    schema: &'static str,
    relation: &'static str,
    alias: &'static str,
    filter: Expr,
) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, relation), alias)
            .and_where(filter)
            .take(),
    )
}

pub(super) fn evidence() -> SelectStatement {
    let avatar = Expr::col(("a", "kind"))
        .eq("avatar")
        .and(Expr::col(("d", "kind")).eq("avatar"))
        .and(Expr::col(("d", "scope")).eq("personal"))
        .and(Expr::col(("d", "owner_id")).equals(("a", "attachment_id")))
        .and(evidence_row(
            "public",
            "profile_avatars",
            "x",
            Expr::col(("x", "user_id"))
                .equals(("a", "attachment_id"))
                .and(Expr::col(("x", "document_version_id")).equals(("v", "id"))),
        ));
    let certificate = Expr::col(("a", "kind"))
        .eq("certificate")
        .and(Expr::col(("d", "kind")).eq("certificate"))
        .and(Expr::col(("d", "scope")).eq("personal"))
        .and(evidence_row(
            "private",
            "qualification_evidence",
            "x",
            Expr::col(("x", "id"))
                .equals(("a", "attachment_id"))
                .and(Expr::col(("x", "document_version_id")).equals(("v", "id")))
                .and(Expr::col(("x", "user_id")).equals(("d", "owner_id")))
                .and(Expr::col(("x", "withdrawn_at")).is_null())
                .and(Expr::col(("x", "sha256")).equals(("v", "sha256"))),
        ));
    let contract = Expr::col(("a", "kind"))
        .eq("contract")
        .and(Expr::col(("d", "kind")).eq("contract"))
        .and(Expr::col(("d", "scope")).eq("personal"))
        .and(Expr::col(("v", "id")).equals(("a", "attachment_id")));
    let organisation_contract = Expr::col(("a", "kind"))
        .eq("organisation_contract")
        .and(Expr::col(("d", "kind")).eq("organisation_contract"))
        .and(Expr::col(("d", "id")).equals(("a", "attachment_id")))
        .and(evidence_row(
            "private",
            "organisation_contract_files",
            "x",
            Expr::col(("x", "document_id"))
                .equals(("d", "id"))
                .and(Expr::col(("x", "version_id")).equals(("v", "id")))
                .and(Expr::col(("x", "expected_sha256")).equals(("v", "sha256"))),
        ));
    let expense = Expr::col(("a", "kind"))
        .eq("expense")
        .and(Expr::col(("v", "sha256")).equals(("a", "digest")))
        .and(Expr::col(("d", "kind")).eq("expense_receipt"))
        .and(evidence_row(
            "private",
            "expense_receipt_reservations",
            "x",
            Expr::col(("x", "expense_id"))
                .equals(("a", "attachment_id"))
                .and(Expr::col(("x", "version_id")).equals(("v", "id")))
                .and(Expr::col(("x", "expected_sha256")).equals(("v", "sha256"))),
        ));
    let course = Expr::col(("a", "kind"))
        .eq("course")
        .and(Expr::col(("v", "sha256")).equals(("a", "digest")))
        .and(
            evidence_row(
                "private",
                "course_teaching_outlines",
                "x",
                Expr::col(("x", "version_id")).equals(("v", "id")),
            )
            .or(evidence_row(
                "private",
                "course_resources",
                "x",
                Expr::col(("x", "version_id"))
                    .equals(("v", "id"))
                    .and(Expr::col(("x", "category")).eq("material")),
            ))
            .or(evidence_row(
                "private",
                "course_exam_documents",
                "x",
                Expr::col(("x", "version_id")).equals(("v", "id")),
            )),
        );
    let website = evidence_row(
        "private",
        "file_worker_website_attachments",
        "w",
        Expr::col(("w", "document_id")).equals(("d", "id")),
    );
    Query::select()
        .columns([
            ("a", "actor_id"),
            ("a", "route"),
            ("a", "attachment_id"),
            ("a", "kind"),
            ("a", "version_id"),
            ("v", "document_id"),
            ("d", "owner_id"),
            ("d", "scope"),
        ])
        .expr_as(Expr::col(("d", "kind")), "document_kind")
        .columns([
            ("v", "object_path"),
            ("v", "original_name"),
            ("v", "mime_type"),
            ("v", "size_bytes"),
            ("v", "sha256"),
        ])
        .from_as(("private", "file_worker_request"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("a", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "file_worker_fence_facts"),
            "f",
            Expr::col(("f", "document_id"))
                .equals(("d", "id"))
                .and(Expr::col(("f", "operation_fence")).not())
                .and(Expr::col(("f", "storage_fence")).not()),
        )
        .and_where(
            Expr::col(("a", "route")).is_in(["file_evidence_metadata", "record_evidence_download"]),
        )
        .and_where(
            Expr::col(("a", "edition"))
                .eq("internal")
                .or(Expr::col(("a", "licensed_read"))
                    .and(Expr::col(("a", "kind")).is_in(["course", "avatar"]))),
        )
        .and_where(website.not())
        .and_where(
            avatar
                .or(certificate)
                .or(contract)
                .or(organisation_contract)
                .or(expense)
                .or(course),
        )
        .take()
}
