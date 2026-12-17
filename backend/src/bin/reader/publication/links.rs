//! Publication relationships and eligible supporting material.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn publication_links() -> SelectStatement {
    Query::select()
        .columns(["job_id", "organisation_id"])
        .from(("private", "reader_job_links"))
        .and_where(super::access())
        .take()
}
pub(super) fn publication_invited() -> SelectStatement {
    Query::select()
        .columns(["job_id", "lecturer_id"])
        .from(("private", "job_publication_invitees"))
        .and_where(Expr::col("cancelled_at").is_null())
        .and_where(super::access())
        .take()
}
pub(super) fn publication_subjects() -> SelectStatement {
    Query::select()
        .columns([("req", "job_id"), ("t", "user_id")])
        .from_as(("public", "job_requirements"), "req")
        .join_as(
            JoinType::InnerJoin,
            ("public", "lecturer_topics"),
            "t",
            Expr::col(("t", "topic_id")).equals(("req", "topic_id")),
        )
        .and_where(super::access())
        .take()
}
pub(super) fn publication_material() -> SelectStatement {
    Query::select()
        .expr(Expr::col(("j", "id")))
        .expr(Expr::col(("v", "sha256")))
        .from_as(("private", "publication_drafts"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_resources"),
            "r",
            Expr::col(("r", "run_id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("r", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(Expr::col(("r", "removed_at")).is_null())
        .and_where(Expr::col(("r", "audience")).is_in(["staff", "all"]))
        .and_where(Expr::col(("r", "category")).eq("material"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .union(
            UnionType::All,
            Query::select()
                .expr(Expr::col(("j", "id")))
                .expr(Expr::col(("v", "sha256")))
                .from_as(("private", "publication_drafts"), "j")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "documents"),
                    "d",
                    Expr::col(("d", "job_id")).equals(("j", "id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "v",
                    Expr::col(("v", "id")).equals(("d", "current_version_id")),
                )
                .and_where(Expr::col(("d", "scope")).eq("job_before"))
                .and_where(Expr::col(("d", "kind")).eq("material"))
                .and_where(Expr::col(("d", "deleted_at")).is_null())
                .and_where(Expr::col(("d", "status")).eq("clean"))
                .and_where(Expr::col(("v", "status")).eq("clean"))
                .take(),
        )
        .take()
}
