//! Queries for the isolated course-registry fixture. The runner holds the
//! document lock while it checks the exact version and all competing uses.
use super::Statement;
use sea_query::{Expr, ExprTrait, Func, LockType, PostgresQueryBuilder, Query};

fn uuid(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("uuid")
}

pub(super) fn document_id(version: &str) -> Statement {
    Query::select()
        .column("document_id")
        .from(("public", "document_versions"))
        .and_where(Expr::col("id").eq(uuid(version)))
        .build(PostgresQueryBuilder)
}

fn locked_row(
    table: &'static str,
    id: &str,
    columns: &[&'static str],
    lock: LockType,
) -> Statement {
    let mut row = Func::cust("pg_catalog.jsonb_build_object");
    for &column in columns {
        row = row
            .arg(Expr::val(column).cast_as("text"))
            .arg(Expr::col(column));
    }
    Query::select()
        .expr(row)
        .from(("public", table))
        .and_where(Expr::col("id").eq(uuid(id)))
        .lock(lock)
        .build(PostgresQueryBuilder)
}

pub(super) fn document(id: &str) -> Statement {
    locked_row(
        "documents",
        id,
        &[
            "id",
            "current_version_id",
            "owner_id",
            "uploaded_by",
            "scope",
            "kind",
            "status",
            "deleted_at",
        ],
        LockType::Update,
    )
}

pub(super) fn version(id: &str) -> Statement {
    locked_row(
        "document_versions",
        id,
        &[
            "id",
            "document_id",
            "uploaded_by",
            "status",
            "sha256",
            "version",
        ],
        LockType::Share,
    )
}

pub(super) fn siblings(doc: &str) -> Statement {
    Query::select()
        .column("id")
        .from(("public", "document_versions"))
        .and_where(Expr::col("document_id").eq(uuid(doc)))
        .limit(2)
        .build(PostgresQueryBuilder)
}

fn registered(table: &'static str, doc: &str) -> Statement {
    Query::select()
        .column("document_id")
        .from(("private", table))
        .and_where(Expr::col("document_id").eq(uuid(doc)))
        .limit(1)
        .build(PostgresQueryBuilder)
}

pub(super) fn support(doc: &str) -> Statement {
    registered("support_attachments", doc)
}

pub(super) fn attached(doc: &str) -> Statement {
    registered("website_enquiry_attachments", doc)
}

pub(super) fn has_course_registry() -> Statement {
    Query::select()
        .expr(
            Expr::from(Func::cust("pg_catalog.to_regclass").arg("private.course_resources"))
                .is_not_null(),
        )
        .build(PostgresQueryBuilder)
}

pub(super) fn course(doc: &str) -> Statement {
    Query::select()
        .column(("document_versions", "document_id"))
        .from(("private", "course_resources"))
        .inner_join(
            ("public", "document_versions"),
            Expr::col(("document_versions", "id")).equals(("course_resources", "version_id")),
        )
        .and_where(Expr::col(("document_versions", "document_id")).eq(uuid(doc)))
        .limit(1)
        .build(PostgresQueryBuilder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::Value;

    const ID: &str = "16d78a63-b632-4584-a455-b3a68c4306cd";

    #[test]
    fn exact_locked_projections_preserve_ownership_fields() {
        for ((query, values), lock, keys) in [
            (
                document(ID),
                "FOR UPDATE",
                &[
                    "id",
                    "current_version_id",
                    "owner_id",
                    "uploaded_by",
                    "scope",
                    "kind",
                    "status",
                    "deleted_at",
                ][..],
            ),
            (
                version(ID),
                "FOR SHARE",
                &[
                    "id",
                    "document_id",
                    "uploaded_by",
                    "status",
                    "sha256",
                    "version",
                ][..],
            ),
        ] {
            assert!(query.ends_with(lock));
            assert!(query.contains("pg_catalog.jsonb_build_object"));
            assert!(!query.contains(ID));
            let expected: Vec<_> = keys.iter().copied().chain([ID]).map(Value::from).collect();
            assert_eq!(values.0, expected);
            for (index, field) in keys.iter().enumerate() {
                let position = index + 1;
                assert!(
                    query.contains(&format!(r#"CAST(${position} AS text), "{field}""#)),
                    "{query}"
                );
            }
        }
    }

    #[test]
    fn competing_uses_are_scoped_to_the_entire_document() {
        let (lookup, values) = document_id(ID);
        assert!(lookup.contains(r#"SELECT "document_id""#));
        assert_eq!(values.0, vec![Value::from(ID)]);
        assert!(support(ID).0.contains(r#""private"."support_attachments""#));
        assert!(
            attached(ID)
                .0
                .contains(r#""private"."website_enquiry_attachments""#)
        );
        assert!(
            course(ID)
                .0
                .contains(r#""document_versions"."id" = "course_resources"."version_id""#)
        );
        for ((query, values), limit) in [
            (support(ID), 1_u64),
            (attached(ID), 1),
            (course(ID), 1),
            (siblings(ID), 2),
        ] {
            assert!(!query.contains(ID));
            assert!(query.contains(r#""document_id" ="#));
            assert!(!query.contains("jsonb_build_object"));
            assert_eq!(values.0, vec![Value::from(ID), Value::from(limit)]);
        }
    }
}
