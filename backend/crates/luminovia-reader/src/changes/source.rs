//! Source facts used to validate an assignment change against current state.
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) fn change_source_v4() -> SelectStatement {
    let teacher = Expr::col(("p", "active")).and(crate::reader_scope::lecturer(("p", "id")));
    let replacement = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "replacement_offers"), "t")
            .and_where(Expr::col(("t", "original_claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("t", "status")).eq("open"))
            .take(),
    );
    let released = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "assignment_sessions"), "x")
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("x", "released_at")).is_not_null())
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("private", "assignment_session_supersessions"), "ss")
                        .and_where(Expr::col(("ss", "session_id")).equals(("x", "id")))
                        .take(),
                )
                .not(),
            )
            .take(),
    );
    let submitted = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "assignment_sessions"), "x")
            .join_as(
                InnerJoin,
                ("private", "delivery_records"),
                "t",
                Expr::col(("t", "session_id")).equals(("x", "id")),
            )
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("t", "latest_submission_id")).is_not_null())
            .take(),
    );
    let disclosed = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_customer_jobs"), "x")
            .and_where(Expr::col(("x", "id")).equals(("j", "id")))
            .take(),
    );
    let sibling = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "x")
            .and_where(Expr::col(("x", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("x", "status")).eq("confirmed"))
            .and_where(Expr::col(("x", "id")).ne(Expr::col(("c", "id"))))
            .take(),
    );
    let claim = |schema, table| {
        Query::select()
            .expr(1)
            .from_as((schema, table), "i")
            .and_where(Expr::col(("i", "claim_id")).equals(("c", "id")))
            .take()
    };
    let invoiced = Expr::exists(claim("public", "invoice_items"));
    let billed = Expr::exists(claim("private", "accounting_customer_items"));
    let under_review = Expr::exists(claim("private", "invoice_review_requests"));
    let reserved = Expr::exists(
        claim("private", "invoice_series_approvals")
            .and_where(Expr::col(("i", "revoked_at")).is_null())
            .take(),
    );
    let evidence = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "assignment_sessions"), "x")
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("private", "delivery_records"), "t")
                        .and_where(Expr::col(("t", "session_id")).equals(("x", "id")))
                        .take(),
                )
                .or(Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("private", "teaching_timesheets"), "t")
                        .and_where(Expr::col(("t", "session_id")).equals(("x", "id")))
                        .take(),
                )),
            )
            .take(),
    );

    let mut query = Query::select();
    query
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("c", "lecturer_id"),
            ("c", "course_run_id"),
            ("c", "staff"),
            ("c", "commissioned"),
        ])
        .expr_as(Expr::col(("c", "status")), "claim_status")
        .columns([
            ("j", "title"),
            ("j", "time_zone"),
            ("j", "delivery_type"),
            ("j", "location"),
            ("j", "description"),
            ("j", "lifecycle_version"),
        ])
        .expr_as(Expr::col(("j", "status")), "job_status")
        .columns([
            ("j", "capacity"),
            ("j", "company_internal"),
            ("b", "amount"),
            ("b", "total_amount"),
            ("b", "currency"),
            ("b", "rate_unit"),
            ("b", "terms"),
            ("p", "display_name"),
            ("m", "version"),
            ("m", "accepted"),
        ])
        .expr_as(
            Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, "amount"),
            "effective_rate",
        )
        .expr_as(
            Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, "total_amount"),
            "effective_total",
        )
        .column(("j", "requires_contract"))
        .expr_as(teacher, "teacher")
        .expr_as(replacement, "replacement")
        .expr_as(released, "released")
        .expr_as(submitted, "submitted")
        .expr_as(Expr::col(("d", "version")), "readiness_version")
        .column(("d", "meeting_url"))
        .columns([("l", "gross_amount"), ("l", "gross_total_amount")])
        .expr_as(Expr::col(("l", "currency")), "gross_currency")
        .expr_as(Expr::col(("l", "organisation_id")), "ledger_company")
        .expr_as(disclosed, "disclosed")
        .expr_as(sibling, "sibling")
        .expr_as(invoiced, "invoiced")
        .expr_as(billed, "billed")
        .expr_as(under_review, "under_review")
        .expr_as(reserved, "reserved");
    super::request_facts(&mut query);
    query
        .expr_as(evidence, "evidence")
        .expr_as(Expr::col(("cr", "organisation_id")), "run_company")
        .from_as(("private", "change_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "b",
            Expr::col(("b", "id")).equals(("c", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "cr",
            Expr::col(("cr", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "client_course_requests"),
            "request",
            Expr::col(("request", "job_id")).equals(("j", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_readiness_settings"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("j", "course_run_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("c", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            Expr::col(("m", "claim_id")).equals(("c", "id")),
        )
        .take()
}

pub(super) fn change_allocations() -> SelectStatement {
    let protected = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "delivery_records"), "t")
            .and_where(Expr::col(("t", "session_id")).equals(("s", "id")))
            .take(),
    )
    .or(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "teaching_timesheets"), "t")
            .and_where(Expr::col(("t", "session_id")).equals(("s", "id")))
            .take(),
    ))
    .or(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_lesson_log_versions"), "t")
            .and_where(Expr::col(("t", "session_id")).equals(("s", "id")))
            .take(),
    ));
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "claim_id"),
            ("s", "lecturer_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .expr_as(protected, "protected")
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "change_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take()
}

pub(super) fn change_source_times() -> SelectStatement {
    let relevant = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "change_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("s", "job_id")))
            .take(),
    );
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "job_id"),
            ("s", "course_session_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("public", "job_sessions"), "s")
        .and_where(relevant)
        .take()
}

pub(super) fn change_versions() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("m", "version")])
        .from_as(("private", "change_claims"), "c")
        .join_as(
            LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            Expr::col(("m", "claim_id")).equals(("c", "id")),
        )
        .take()
}

#[test]
fn change_source_preserves_request_columns_and_evidence_facts() {
    use sea_query::PostgresQueryBuilder;
    let source = change_source_v4().to_string(PostgresQueryBuilder);
    let allocations = change_allocations().to_string(PostgresQueryBuilder);
    let times = change_source_times().to_string(PostgresQueryBuilder);
    let versions = change_versions().to_string(PostgresQueryBuilder);
    let reserved = source.find(r#"AS "reserved""#).unwrap();
    let requested = source.find(r#"AS "requested""#).unwrap();
    let evidence = source.find(r#"AS "evidence""#).unwrap();
    assert!(reserved < requested && requested < evidence);
    assert!(source.contains("course_run_id"));
    assert!(source.contains("effective_rate"));
    assert!(source.contains("latest_submission_id"));
    assert!(source.contains(r#""d"."version" AS "readiness_version""#));
    assert!(allocations.contains("course_lesson_log_versions"));
    assert!(allocations.contains(r#""released_at" IS NULL"#));
    assert!(times.contains("change_claims"));
    assert!(versions.contains("assignment_amendments"));
}
