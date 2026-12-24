//! Offline Academy export. Keep the eligibility rules for participant files
//! and their links together so neither can expose a withdrawn submission.
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement};

fn version(column: &'static str) -> Expr {
    Expr::col(("version", column))
}

fn document(column: &'static str) -> Expr {
    Expr::col(("document", column))
}

fn visible_versions() -> SelectStatement {
    let deleting = Query::select()
        .column("target_id")
        .from_as(("private", "deletion_operations"), "op")
        .and_where(Expr::col(("op", "kind")).eq("document"))
        .and_where(Expr::col(("op", "target_id")).equals(("document", "id")))
        .take();
    Query::select()
        .from_as(("public", "document_versions"), "version")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "document",
            document("id").equals(("version", "document_id")),
        )
        .and_where(version("status").eq("clean"))
        .and_where(document("deleted_at").is_null())
        .and_where(Expr::exists(deleting).not())
        .take()
}

fn current_version() -> Expr {
    document("current_version_id").equals(("version", "id"))
}

fn participant_document() -> Expr {
    document("kind")
        .eq("participant_submission")
        .and(current_version())
        .and(document("status").eq("clean"))
        .and(version("version").eq(1))
}

fn active_submission() -> Expr {
    Expr::col(("submission", "version_id"))
        .equals(("version", "id"))
        .and(Expr::col(("submission", "expected_sha256")).equals(("version", "sha256")))
        .and(Expr::col(("submission", "withdrawn_at")).is_null())
}

pub(super) fn course_submission_links() -> SelectStatement {
    visible_versions()
        .column(("submission", "run_id"))
        .column(("document", "owner_id"))
        .expr_as(version("id"), "version_id")
        .expr_as(version("created_at"), "submitted_at")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_submissions"),
            "submission",
            active_submission(),
        )
        .and_where(participant_document())
        .order_by(("submission", "run_id"), Order::Asc)
        .order_by(("version", "created_at"), Order::Asc)
        .order_by(("version", "id"), Order::Asc)
        .take()
}

fn linked_material(table: &'static str) -> SelectStatement {
    Query::select()
        .column(("r", "version_id"))
        .from_as(("private", table), "r")
        .and_where(Expr::col(("r", "version_id")).equals(("version", "id")))
        .and_where(Expr::col(("r", "removed_at")).is_null())
        .take()
}

fn attendance() -> SelectStatement {
    Query::select()
        .column(("e", "version_id"))
        .from_as(("private", "course_attendance_evidence"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "id")).equals(("e", "session_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_course_material_intake"),
            "i",
            Expr::col(("i", "run_id"))
                .equals(("s", "course_run_id"))
                .and(Expr::col(("i", "session_id")).equals(("e", "session_id")))
                .and(Expr::col(("i", "version_id")).equals(("e", "version_id"))),
        )
        .and_where(Expr::col(("e", "version_id")).equals(("version", "id")))
        .and_where(Expr::col(("e", "source")).eq("academy_scan"))
        .and_where(Expr::col(("i", "purpose")).eq("attendance_evidence"))
        .and_where(Expr::col(("i", "expected_sha256")).equals(("version", "sha256")))
        .take()
}

pub(super) fn files() -> SelectStatement {
    let submission = Query::select()
        .column(("submission", "version_id"))
        .from_as(("private", "course_submissions"), "submission")
        .and_where(active_submission())
        .take();
    let mut files = visible_versions();
    for field in [
        "id",
        "document_id",
        "version",
        "object_path",
        "original_name",
        "mime_type",
        "size_bytes",
        "sha256",
        "scanner_version",
    ] {
        files.column(("version", field));
    }
    files
        .column(("document", "kind"))
        .column(("document", "scope"))
        .expr_as(document("status"), "document_status")
        .expr_as(document("mime_type"), "document_mime")
        .expr_as(current_version(), "current_version")
        .expr_as(
            document("owner_id").equals(("version", "uploaded_by")),
            "owner_matches",
        )
        .expr_as(
            document("uploaded_by").equals(("version", "uploaded_by")),
            "uploader_matches",
        );
    let material = document("kind").eq("material");
    for (flag, link) in [
        ("resource", linked_material("course_resources")),
        ("exam", linked_material("course_exam_documents")),
        ("attendance_link", attendance()),
    ] {
        files.expr_as(
            Expr::case(material.clone(), Expr::exists(link)).finally(false),
            flag,
        );
    }
    files
        .and_where(material.or(participant_document().and(Expr::exists(submission))))
        .order_by(("version", "id"), Order::Asc)
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn both_sections_exclude_deleted_and_unverified_submissions() {
        for query in [files(), course_submission_links()] {
            let sql = query.to_string(PostgresQueryBuilder);
            assert!(!sql.contains('$'));
            for predicate in [
                r#""document"."deleted_at" IS NULL"#,
                r#""op"."target_id" = "document"."id""#,
                r#""version"."status" = 'clean'"#,
                r#""document"."status" = 'clean'"#,
                r#""version"."version" = 1"#,
                r#""document"."current_version_id" = "version"."id""#,
                r#""submission"."withdrawn_at" IS NULL"#,
                r#""submission"."expected_sha256" = "version"."sha256""#,
            ] {
                assert!(sql.contains(predicate), "{predicate} missing from {sql}");
            }
        }
    }

    #[test]
    fn material_evidence_is_tied_to_a_scanned_session_and_digest() {
        let sql = files().to_string(PostgresQueryBuilder);
        assert_eq!(sql.matches(r#""r"."removed_at" IS NULL"#).count(), 2);
        for predicate in [
            r#""i"."run_id" = "s"."course_run_id""#,
            r#""i"."session_id" = "e"."session_id""#,
            r#""i"."version_id" = "e"."version_id""#,
            r#""i"."expected_sha256" = "version"."sha256""#,
            r#""e"."source" = 'academy_scan'"#,
            r#""i"."purpose" = 'attendance_evidence'"#,
        ] {
            assert!(sql.contains(predicate), "{predicate} missing from {sql}");
        }
    }
}
