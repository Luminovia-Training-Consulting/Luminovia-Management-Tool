//! Exam papers visible to the learning worker and clear of deletion fences.

use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    let document = Expr::col(("op", "kind"))
        .eq("document")
        .and(Expr::col(("op", "target_id")).equals(("d", "id")));
    let account = Expr::col(("op", "kind"))
        .eq("account")
        .and(Expr::col(("op", "status")).ne("completed"))
        .and(Expr::col(("op", "target_id")).is_in([
            Expr::col(("d", "owner_id")),
            Expr::col(("d", "uploaded_by")),
        ]));
    let operations = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_operations"), "op")
        .and_where(document.or(account))
        .take();
    let fences = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "document_versions"), "stored")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_storage_fences"),
            "f",
            Expr::col(("f", "path")).equals(("stored", "object_path")),
        )
        .and_where(Expr::col(("stored", "document_id")).equals(("d", "id")))
        .and_where(Expr::col(("f", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
        .take();

    let mut query = crate::exam_papers::versions(crate::exam_papers::Scope::Worker);
    query
        .and_where(Expr::exists(operations).not())
        .and_where(Expr::exists(fences).not());
    query
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn paper_scan_keeps_worker_scope() {
        let sql = statement().to_string(PostgresQueryBuilder);
        for guard in [
            r#""private"."learning_worker_window""#,
            r#""is_exam""#,
            r#""assignment_id" IS NULL"#,
            r#"AS "paper_id""#,
            r#""audience""#,
        ] {
            assert!(sql.contains(guard), "{guard} missing from {sql}");
        }
    }

    #[test]
    fn paper_scan_excludes_deletions_and_fences_across_versions() {
        let sql = statement().to_string(PostgresQueryBuilder);
        for guard in [
            r#"NOT EXISTS(SELECT 1 FROM "private"."deletion_operations" AS "op""#,
            r#""op"."kind" = 'document' AND "op"."target_id" = "d"."id""#,
            r#""op"."kind" = 'account' AND "op"."status" <> 'completed' AND "op"."target_id" IN ("d"."owner_id", "d"."uploaded_by")"#,
            r#"NOT EXISTS(SELECT 1 FROM "public"."document_versions" AS "stored""#,
            r#""f"."path" = "stored"."object_path""#,
            r#""stored"."document_id" = "d"."id""#,
            r#""f"."bucket" IN ('portal-clean', 'portal-quarantine')"#,
        ] {
            assert!(sql.contains(guard), "{guard} missing from {sql}");
        }
    }
}
