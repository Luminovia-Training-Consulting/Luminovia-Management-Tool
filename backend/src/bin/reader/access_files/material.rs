use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn access_file_material() -> SelectStatement {
    let attendance = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_attendance_evidence"), "e")
        .and_where(
            Expr::col(("e", "resource_id"))
                .equals(("x", "id"))
                .or(Expr::col(("e", "version_id")).equals(("v", "id"))),
        )
        .take();
    let exams = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_exam_documents"), "e")
        .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
        .take();
    let deleting = crate::file_receipts::material_deletion([
        ("x", "id"),
        ("v", "id"),
        ("c", "id"),
        ("d", "id"),
        ("d", "owner_id"),
        ("d", "uploaded_by"),
        ("c", "organisation_id"),
        ("x", "created_by"),
    ]);
    Query::select()
        .columns([("v", "id")])
        .expr_as(Expr::col(("d", "id")), "document_id")
        .columns([
            ("v", "original_name"),
            ("v", "object_path"),
            ("v", "sha256"),
            ("v", "mime_type"),
        ])
        .from_as(("private", "access_file_keys"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_resources"),
            "x",
            Expr::col(("x", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("x", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id")).equals(("x", "run_id")).and(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("c", "client")))
                    .or(Expr::col(("c", "learner"))),
            ),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("x", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null())
                .and(Expr::col(("d", "unfenced"))),
        )
        .and_where(Expr::col(("a", "route")).eq("/rpc/course_document_access"))
        .and_where(Expr::col(("a", "kind")).eq("resource"))
        .and_where(
            Expr::col(("a", "internal"))
                .or(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$")),
        )
        .and_where(
            Expr::col(("c", "manager"))
                .or(Expr::col(("c", "teacher")))
                .or(Expr::col(("x", "audience")).eq("all"))
                .or(Expr::col(("c", "client")).and(Expr::col(("x", "audience")).eq("client")))
                .or(Expr::col(("c", "learner"))
                    .and(Expr::col(("x", "audience")).eq("participants"))),
        )
        .and_where(
            Expr::col(("c", "premium")).or(Expr::col(("x", "category"))
                .eq("material")
                .and(Expr::col(("d", "kind")).eq("material"))
                .and(Expr::not(Expr::exists(attendance)))
                .and(Expr::not(Expr::exists(exams)))),
        )
        .and_where(deleting.not())
        .take()
}
