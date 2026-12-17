//! File projections used by the readiness reader. Keep all document exclusion
//! and ownership checks in the typed query so callers cannot broaden scope.
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn start_job_files() -> SelectStatement {
    let run = Query::select()
        .expr(Expr::col("id"))
        .from(("private", "readiness_runs"))
        .take();
    let teaching = Query::select()
        .expr(Expr::col("job_id"))
        .from(("private", "start_teaching"))
        .take();
    let lecturer_claim = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    let message_owner = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "messages"), "m")
        .and_where(Expr::col(("m", "document_id")).equals(("d", "id")))
        .and_where(Expr::col(("m", "room_id")).equals(("d", "room_id")))
        .and_where(Expr::col(("m", "deleted_at")).is_null())
        .take();
    let room = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "chat_rooms"), "room")
        .and_where(Expr::col(("room", "id")).equals(("d", "room_id")))
        .and_where(Expr::col(("room", "job_id")).equals(("j", "id")))
        .take();

    let job_manager = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("jobs.manage"))
            .take(),
    );
    let visible_job = Query::select()
        .column("id")
        .from(("private", "reader_visible_jobs"))
        .take();
    let job_document = Expr::col(("d", "scope"))
        .is_in(["job_before", "job_after"])
        .and(Expr::col(("d", "message_only")).not())
        .and(Expr::col(("d", "job_id")).equals(("j", "id")))
        .and(
            Expr::col(("d", "kind"))
                .ne("material")
                .or(Expr::col(("j", "id")).in_subquery(visible_job)),
        )
        .and(
            job_manager.or(Expr::col(("a", "lecturer")).and(
                Expr::col(("d", "scope"))
                    .eq("job_before")
                    .and(Expr::col(("j", "status")).eq("published"))
                    .or(Expr::exists(lecturer_claim)),
            )),
        );
    Query::select()
        .expr_as(Expr::col(("j", "id")), "job_id")
        .expr(Expr::col(("j", "course_run_id")))
        .expr(Expr::col(("d", "id")))
        .expr_as(Expr::col(("d", "original_name")), "name")
        .columns([("d", "created_at"), ("d", "kind")])
        .expr_as(Expr::col(("d", "job_id")), "direct_job")
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "document_versions"), "v")
                    .and_where(Expr::col(("v", "id")).equals(("d", "current_version_id")))
                    .and_where(Expr::col(("v", "status")).eq("clean"))
                    .and_where(Expr::col(("v", "sha256")).is_not_null())
                    .take(),
            ),
            "clean_version",
        )
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "job_id"))
                .equals(("j", "id"))
                .or(Expr::exists(room)),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "internal")).and(
                Expr::col(("j", "course_run_id"))
                    .in_subquery(run)
                    .or(Expr::col(("j", "id")).in_subquery(teaching)),
            ),
        )
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("d", "kind")).is_not_in([
            "participant_submission",
            "organisation_contract",
            "portfolio_evidence",
            "scorm_package",
            "h5p_package",
            "expense_receipt",
        ]))
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(crate::outline_dao::storage_fence().not())
        .and_where(not_exists_doc("support_attachments"))
        .and_where(not_exists_doc("company_invoice_intakes"))
        .and_where(not_exists_doc("accounting_customer_invoices"))
        .and_where(not_exists_doc("accounting_customer_credit_notes"))
        .and_where(
            job_document.or(Expr::col(("d", "scope"))
                .eq("room")
                .and(
                    Expr::col(("d", "room_id")).in_subquery(
                        Query::select()
                            .expr(Expr::col("id"))
                            .from(("private", "reader_task_rooms"))
                            .take(),
                    ),
                )
                .and(
                    Expr::col(("d", "message_only"))
                        .not()
                        .or(Expr::col(("d", "kind")).eq("chat").and(
                            Expr::col(("d", "owner_id"))
                                .equals(("a", "id"))
                                .or(Expr::exists(message_owner)),
                        )),
                )),
        )
        .take()
}

fn not_exists_doc(table: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", table), "x")
            .and_where(Expr::col(("x", "document_id")).equals(("d", "id")))
            .take(),
    )
    .not()
}

pub(super) fn start_materials() -> SelectStatement {
    let exam = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_exam_documents"), "e")
        .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
        .take();
    let attendance = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_attendance_evidence"), "e")
        .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
        .take();
    Query::select()
        .columns([("x", "run_id"), ("x", "id"), ("x", "version_id")])
        .expr_as(Expr::col(("v", "original_name")), "name")
        .columns([("v", "sha256"), ("x", "category"), ("x", "created_at")])
        .from_as(("private", "course_resources"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("x", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("x", "run_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("x", "removed_at")).is_null())
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "start_teaching"), "t")
                .and_where(Expr::col(("t", "course_run_id")).equals(("x", "run_id")))
                .and_where(Expr::col(("t", "materials")).eq(true))
                .and_where(
                    Expr::col(("t", "premium"))
                        .eq(true)
                        .or(Expr::col(("x", "category"))
                            .eq("material")
                            .and(Expr::exists(attendance).not())
                            .and(Expr::exists(exam).not())),
                )
                .take(),
        ))
        .and_where(
            Expr::col(("a", "manager"))
                .eq(true)
                .or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_company_blocks"), "b")
                        .and_where(
                            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                )
                .not())
                .or(Expr::col(("x", "audience")).is_in(["client", "all"]).and(
                    Expr::col(("r", "organisation_id")).in_subquery(
                        Query::select()
                            .expr(Expr::col("organisation_id"))
                            .from(("private", "reader_lms_clients"))
                            .take(),
                    ),
                )),
        )
        .and_where(not_exists_doc("support_attachments"))
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "company_invoice_intakes"), "f")
                    .and_where(Expr::col(("f", "document_id")).equals(("d", "id")))
                    .and_where(Expr::col(("f", "status")).eq("pending"))
                    .take(),
            )
            .not(),
        )
        .and_where(not_exists_doc("accounting_customer_invoices"))
        .and_where(not_exists_doc("accounting_customer_credit_notes"))
        .and_where(material_deletion().not())
        .take()
}

fn material_deletion() -> Expr {
    let course_resources = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_function(
                Func::cust("pg_catalog.jsonb_array_elements").arg(Expr::col(("op", "scope"))),
                "e",
            )
            .and_where(
                Expr::col("e")
                    .binary(PgBinOper::CastJsonField, "table")
                    .eq("private.course_resources"),
            )
            .take(),
    );
    let related_target = Expr::col(("op", "target_id")).is_in(
        [
            ("x", "id"),
            ("v", "id"),
            ("r", "id"),
            ("d", "id"),
            ("d", "owner_id"),
            ("d", "uploaded_by"),
            ("r", "organisation_id"),
        ]
        .map(Expr::col),
    );
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "op")
            .and_where(Expr::col(("op", "status")).ne("completed"))
            .and_where(related_target.or(course_resources))
            .take(),
    )
}
