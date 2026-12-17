use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn block_slots() -> SelectStatement {
    let jobs = Query::select()
        .column("job_id")
        .from(("private", "block_jobs"))
        .take();
    let offers = Query::select()
        .column("job_id")
        .from(("private", "block_offers"))
        .take();
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "job_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("public", "job_sessions"), "s")
        .and_where(
            Expr::col(("s", "job_id"))
                .in_subquery(jobs)
                .or(Expr::col(("s", "job_id")).in_subquery(offers)),
        )
        .take()
}

pub(super) fn block_internal_links() -> SelectStatement {
    Query::select()
        .columns([
            ("l", "organisation_id"),
            ("l", "source_key"),
            ("l", "external_id"),
            ("l", "sha256"),
            ("v", "document_id"),
            ("l", "document_version_id"),
        ])
        .from_as(("private", "training_block_internal_documents"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("l", "document_version_id")),
        )
        .and_where(Expr::from(
            Query::select()
                .column("manager")
                .from(("private", "block_actor"))
                .take(),
        ))
        .take()
}

pub(super) fn block_links() -> SelectStatement {
    let claim = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("l", "job_id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    Query::select()
        .columns([
            ("l", "job_id"),
            ("l", "sha256"),
            ("v", "document_id"),
            ("l", "document_version_id"),
            ("l", "release_to_lecturers"),
        ])
        .expr_as(Expr::col(("v", "original_name")), "name")
        .from_as(("private", "training_block_document_links"), "l")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("l", "document_version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "block_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "manager")).or(Expr::col(("a", "teacher"))
                .and(
                    Expr::col(("l", "job_id")).in_subquery(
                        Query::select()
                            .column("id")
                            .from(("private", "reader_visible_jobs"))
                            .take(),
                    ),
                )
                .and(Expr::col(("l", "release_to_lecturers")))
                .and(Expr::col(("v", "sha256")).equals(("l", "sha256")))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("d", "status")).eq("clean"))
                .and(Expr::col(("d", "scope")).eq("personal"))
                .and(Expr::col(("d", "kind")).eq("material"))
                .and(Expr::col(("d", "deleted_at")).is_null())
                .and(Expr::exists(claim))),
        )
        .take()
}

pub(super) fn block_answers() -> SelectStatement {
    Query::select()
        .columns([("x", "job_id"), ("x", "lecturer_id")])
        .expr_as(Expr::col(("p", "display_name")), "name")
        .columns([("x", "response"), ("x", "changed_at")])
        .from_as(("private", "training_block_responses"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("x", "lecturer_id")),
        )
        .and_where(Expr::from(
            Query::select()
                .column("manager")
                .from(("private", "block_actor"))
                .take(),
        ))
        .take()
}
