//! Retained course files available only through the explicit admin inspection route.
use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn access_file_retained_run() -> SelectStatement {
    let premium = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_premium_settings"), "p")
        .and_where(Expr::col(("p", "organisation_id")).equals(("o", "id")))
        .and_where(Expr::col(("p", "enabled")))
        .and_where(Expr::col(("p", "activation")))
        .take();
    Query::select()
        .expr_as(Expr::col(("r", "id")), "id")
        .expr_as(Expr::col(("o", "id")), "org")
        .from_as(("private", "access_file_keys"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "run_key"))
                .and(Expr::col(("r", "organisation_id")).equals(("a", "org"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("a", "org")),
        )
        .and_where(Expr::col(("a", "route")).eq("/rpc/retained_course_file_access"))
        .and_where(Expr::col(("a", "admin")))
        .and_where(Expr::col(("a", "internal")))
        .and_where(
            Expr::col(("o", "archived_at"))
                .is_not_null()
                .or(Expr::exists(premium).not()),
        )
        .take()
}

pub(super) fn access_file_retained() -> SelectStatement {
    let files = Query::select()
        .expr_as(Expr::val("material"), "kind")
        .expr(Expr::col("id"))
        .expr(Expr::col("run_id"))
        .expr(Expr::col("version_id"))
        .from(("private", "course_resources"))
        .and_where(Expr::col("category").eq("material"))
        .union(
            sea_query::UnionType::All,
            Query::select()
                .expr(Expr::val("exam"))
                .expr(Expr::col("id"))
                .expr(Expr::col("run_id"))
                .expr(Expr::col("version_id"))
                .from(("private", "course_exam_documents"))
                .take(),
        )
        .take();
    Query::select()
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([
            ("v", "original_name"),
            ("v", "mime_type"),
            ("v", "size_bytes"),
            ("v", "sha256"),
        ])
        .expr_as(Expr::col(("r", "id")), "run_id")
        .from_as(("private", "access_file_retained_run"), "r")
        .join_as(
            JoinType::CrossJoin,
            ("private", "access_file_keys"),
            "a",
            Expr::val(true),
        )
        .join_subquery(
            JoinType::InnerJoin,
            files,
            "f",
            Expr::col(("f", "id")).equals(("a", "target")).and(
                Expr::col(("f", "kind"))
                    .equals(("a", "kind"))
                    .and(Expr::col(("f", "version_id")).equals(("a", "version_key"))),
            ),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("f", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("f", "run_id")).equals(("r", "id")))
        .and_where(crate::file_receipts::unfenced())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and_where(Expr::col(("v", "size_bytes")).between(1, 104857600))
        .and_where(
            Expr::col(("f", "kind"))
                .ne("exam")
                .or(Expr::col(("v", "mime_type")).eq("application/pdf")),
        )
        .take()
}
