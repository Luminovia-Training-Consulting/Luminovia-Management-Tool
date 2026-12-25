//! Preserve the deletion login's target predicates on every read.
use super::{LIMIT, PgConnection, Result, checked};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
fn actor() -> Expr {
    crate::invoice_repository::builder::auth_uid()
}
pub(super) async fn roles(db: &mut PgConnection, target: &str) -> Result<Vec<(bool, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("user_id").eq(actor()))
            .expr(text("role"))
            .from(("public", "user_roles"))
            .and_where(Expr::col("user_id").is_in([actor(), uuid(target)])),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn prior_rank(db: &mut PgConnection, operation: &str) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .column("target_rank")
            .from(("private", "deletion_operations"))
            .and_where(Expr::col("id").eq(uuid(operation)))
            .and_where(Expr::col("kind").eq("account"))
            .and_where(Expr::col("actor_id").eq(actor()))
            .and_where(Expr::col("target_id").ne(actor()))
            .and_where(Expr::col("target_rank").between(0i32, 3i32)),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn retired_owner(db: &mut PgConnection, target: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(actor().cast_as("text"))
            .from(("private", "deletion_document_target"))
            .and_where(Expr::col("id").eq(uuid(target)))
            .and_where(Expr::col("retired_material")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn pending(db: &mut PgConnection, target: &str) -> Result<usize> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "deletion_operations"))
            .and_where(Expr::col("actor_id").eq(uuid(target)))
            .and_where(Expr::col("authority").is_in(["owner", "scoped"]))
            .and_where(Expr::col("status").ne("completed"))
            .limit(LIMIT as u64 + 1),
    );
    Ok(checked(sqlx::query_with(sql, args).fetch_all(db).await?)?.len())
}
pub(super) async fn immutable(db: &mut PgConnection, organisation: bool) -> Result<Vec<String>> {
    use sea_query::{UnionType, extension::postgres::PgFunc};
    let fixed = |s: &'static str| Expr::Constant(s.into());
    let mut relations = Query::select()
        .expr(
            Expr::col(("t", "tgrelid"))
                .cast_as("regclass")
                .cast_as("text"),
        )
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_proc"),
            "f",
            Expr::col(("f", "oid")).equals(("t", "tgfoid")),
        )
        .and_where(Expr::col(("t", "tgenabled")).is_in(["O", "A"].map(fixed)))
        .and_where(Expr::col(("t", "tgtype")).bit_and(11i32).eq(11i32))
        .and_where(Expr::col(("f", "pronamespace")).eq(fixed("private").cast_as("regnamespace")))
        .and_where(Expr::col(("f", "proname")).is_in([
            "immutable_delivery_evidence",
            "immutable_assignment_amendment",
            "immutable_accounting_record",
        ]))
        .take();
    if organisation {
        let unsupported = Query::select()
            .expr(
                Expr::col(("c", "conrelid"))
                    .cast_as("regclass")
                    .cast_as("text"),
            )
            .from_as(("pg_catalog", "pg_constraint"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_attribute"),
                "a",
                Expr::col(("a", "attrelid"))
                    .equals(("c", "conrelid"))
                    .and(Expr::col(("a", "attnum")).eq(PgFunc::any(Expr::col(("c", "conkey"))))),
            )
            .and_where(Expr::col(("c", "contype")).eq(fixed("p")))
            .and_where(
                Expr::col(("c", "connamespace"))
                    .is_in(["public", "private"].map(|v| fixed(v).cast_as("regnamespace"))),
            )
            .and_where(Expr::col(("a", "atttypid")).is_not_in(
                ["uuid", "smallint", "integer", "bigint"].map(|v| fixed(v).cast_as("regtype")),
            ))
            .take();
        relations.union(UnionType::All, unsupported);
    }
    let (sql, args) = statement(relations.limit(LIMIT as u64 + 1));
    checked(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

// The scope serializes predicates under alias x. Use the same single-target
// security view as the preflight, so this expression needs no literal values.
pub(super) fn retired_resources() -> String {
    let (query, args) = statement(
        Query::select()
            .column(("v", "id"))
            .from_as(("public", "document_versions"), "v")
            .inner_join(
                ("private", "deletion_document_target"),
                Expr::col(("v", "document_id")).equals(("deletion_document_target", "id")),
            )
            .and_where(Expr::col(("deletion_document_target", "retired_material")))
            .and_where(Expr::col(("v", "uploaded_by")).eq(actor()))
            .and_where(Expr::col(("v", "id")).equals(("x", "version_id")))
            .and_where(Expr::col(("x", "removed_at")).is_not_null())
            .and_where(Expr::col(("x", "created_by")).eq(actor()))
            .and_where(
                Expr::exists(
                    Query::select()
                        .column("resource_id")
                        .from(("private", "course_resource_acknowledgements"))
                        .and_where(Expr::col("resource_id").equals(("x", "id")))
                        .take(),
                )
                .not(),
            ),
    );
    assert!(args.0.0.is_empty());
    // Scope::selector rewrites x. when following references into a child.
    // Normalize only this fixed outer alias, never input or column names.
    format!("exists ({})", query.0.replace("\"x\".", "x."))
}

#[test]
fn nested_resource_selectors_correlate_all_outer_fields() {
    let nested = retired_resources().replace("x.", "child.");
    assert!(!nested.contains("\"x\"."));
    for column in ["id", "removed_at", "version_id", "created_by"] {
        assert!(nested.contains(&format!("child.\"{column}\"")));
    }
    assert!(nested.contains("course_resource_acknowledgements"));
}
