use crate::commands::{setting_uuid, uid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Order, Query, SelectStatement,
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn has(schema: &'static str, table: &'static str, alias: &'static str, condition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as((schema, table), alias)
            .and_where(condition)
            .take(),
    )
}
fn fenced(id: Expr) -> Expr {
    has("private", "learning_file_fences", "f", c("f", "id").eq(id))
}

/// A negative answer rules out a replay without planning any access joins.
/// The upload actor is always the authenticated caller, never the selected owner.
pub(super) fn reservation_exists() -> SelectStatement {
    Query::select()
        .expr_as(
            has(
                "public",
                "document_versions",
                "v",
                c("v", "uploaded_by")
                    .eq(uid())
                    .and(c("v", "client_id").eq(setting_uuid("luminovia.resv_client"))),
            ),
            "present",
        )
        .take()
}

pub(super) fn reservation_prior() -> SelectStatement {
    // Both sets are bounded by the current request. Project their non-null
    // keys independently so replay does not plan correlated access subqueries.
    let room = Query::select()
        .column(("r", "id"))
        .from_as(("public", "chat_rooms"), "r")
        .join_as(
            InnerJoin,
            ("private", "reservation_room_access"),
            "visible",
            c("visible", "id").equals(("r", "id")),
        )
        .and_where(c("r", "kind").eq("participant_course"))
        .take();
    let own_room = c("a", "internal")
        .and(c("a", "participant"))
        .and(c("d", "uploaded_by").equals(("a", "id")))
        .and(c("d", "current_version_id").equals(("v", "id")))
        .and(c("v", "version").eq(1))
        .and(c("d", "scope").eq("room"))
        .and(c("d", "kind").eq("chat"))
        .and(c("d", "message_only"))
        .and(c("d", "room_id").is_not_null())
        .and(c("d", "room_id").in_subquery(room));
    let special = c("a", "kind")
        .is_in([
            "portfolio_evidence",
            "scorm_package",
            "h5p_package",
            "expense_receipt",
        ])
        .and(c("d", "kind").equals(("a", "kind")));
    let access = c("d", "id")
        .in_subquery(
            Query::select()
                .column("id")
                .from(("private", "reservation_document_access"))
                .take(),
        )
        .or(c("d", "owner_id")
            .equals(("a", "id"))
            .and(c("d", "deleted_at").is_null())
            .and(fenced(c("d", "id")).not())
            .and(special.or(own_room)));
    Query::select()
        .expr_as(c("d", "id"), "document_id")
        .expr_as(c("v", "id"), "version_id")
        .columns([
            ("v", "version"),
            ("v", "object_path"),
            ("v", "status"),
            ("v", "original_name"),
            ("v", "mime_type"),
            ("v", "size_bytes"),
            ("d", "owner_id"),
            ("d", "kind"),
            ("d", "scope"),
            ("d", "room_id"),
            ("d", "job_id"),
            ("d", "message_only"),
        ])
        .expr_as(access, "accessible")
        .from_as(("private", "reservation_scope"), "a")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            c("v", "uploaded_by")
                .equals(("a", "id"))
                .and(c("v", "client_id").equals(("a", "client_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            c("d", "id").equals(("v", "document_id")),
        )
        .take()
}

#[test]
fn replay_keeps_access_checks_bound_to_the_exact_actor_document_and_room() {
    let sql = reservation_prior().to_string(sea_query::PostgresQueryBuilder);
    for guard in [
        r#""v"."uploaded_by" = "a"."id""#,
        r#""v"."client_id" = "a"."client_id""#,
        r#""d"."id" IN (SELECT "id" FROM "private"."reservation_document_access""#,
        r#""d"."room_id" IS NOT NULL"#,
        r#""d"."room_id" IN (SELECT "r"."id""#,
        r#""private"."reservation_room_access""#,
        r#""r"."kind" = 'participant_course'"#,
        r#""private"."learning_file_fences""#,
    ] {
        assert!(sql.contains(guard), "{guard} missing from {sql}");
    }
}

#[test]
fn reservation_probe_is_self_scoped_and_independent_of_access_joins() {
    let sql = reservation_exists().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.starts_with("SELECT EXISTS("), "{sql}");
    assert!(
        sql.contains(r#"FROM "public"."document_versions" AS "v""#),
        "{sql}"
    );
    assert!(sql.contains(r#""v"."uploaded_by" = auth.uid()"#), "{sql}");
    assert!(sql.contains(r#"AND "v"."client_id" = CAST(NULLIF(pg_catalog.current_setting('luminovia.resv_client', TRUE), '') AS uuid)"#), "{sql}");
    assert!(
        !sql.contains("JOIN") && !sql.contains("resv_owner"),
        "{sql}"
    );
}

pub(super) fn reservation_versions() -> SelectStatement {
    Query::select()
        .column(("v", "version"))
        .expr_as(
            has(
                "private",
                "organisation_contract_files",
                "f",
                c("f", "document_id").equals(("v", "document_id")),
            ),
            "contract_bound",
        )
        .from_as(("private", "reservation_scope"), "a")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            c("v", "document_id")
                .equals(("a", "document_id"))
                .and(c("v", "document_id").equals(("a", "replace_id"))),
        )
        .take()
}

pub(super) fn reservation_recent() -> SelectStatement {
    Query::select()
        .column(("v", "created_at"))
        .from_as(("private", "reservation_scope"), "a")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            c("v", "uploaded_by").equals(("a", "id")),
        )
        .order_by(("v", "created_at"), Order::Desc)
        .limit(10)
        .take()
}

pub(super) fn reservation_stored_sizes() -> SelectStatement {
    Query::select()
        .expr_as(c("v", "size_bytes").cast_as("bigint"), "size_bytes")
        .expr_as(
            c("d", "owner_id")
                .is_not_null()
                .and(c("d", "owner_id").equals(("a", "owner_id"))),
            "owned",
        )
        .from_as(("private", "reservation_scope"), "a")
        .join_as(
            CrossJoin,
            ("public", "document_versions"),
            "v",
            Expr::val(true),
        )
        .join_as(
            LeftJoin,
            ("public", "documents"),
            "d",
            c("d", "id").equals(("v", "document_id")),
        )
        .and_where(c("a", "owner_id").is_not_null())
        .take()
}

pub(super) fn reservation_usage() -> SelectStatement {
    let limit = Query::select()
        .expr(
            Func::cust("pg_catalog.jsonb_extract_path_text")
                .arg(c("l", "terms"))
                .arg("limits")
                .arg("storage_bytes")
                .cast_as("bigint"),
        )
        .from_as(("private", "installation_identity"), "i")
        .join_as(
            InnerJoin,
            ("private", "installation_verified_licence"),
            "l",
            c("l", "installation_id").equals(("i", "installation_id")),
        )
        .and_where(c("i", "singleton"))
        .and_where(c("i", "edition").ne("internal"))
        .take();
    let null = || Expr::val(None::<String>).cast_as("text");
    Query::select()
        .expr_as(null(), "owner_used")
        .expr_as(null(), "total_used")
        .expr_as(Expr::from(limit), "licensed_limit")
        .from_as(("private", "reservation_scope"), "a")
        .take()
}

pub(super) fn reservation_contract_prior() -> SelectStatement {
    let good = c("d", "kind")
        .eq("organisation_contract")
        .and(c("d", "current_version_id").equals(("p", "version_id")))
        .and(c("d", "deleted_at").is_null())
        .and(fenced(c("p", "document_id")).not());
    Query::select()
        .columns([
            ("p", "version_id"),
            ("x", "organisation_id"),
            ("x", "shared_with_company"),
            ("x", "expected_sha256"),
        ])
        .expr_as(good, "document_ok")
        .from_as(("private", "reservation_prior"), "p")
        .join_as(
            InnerJoin,
            ("private", "organisation_contract_files"),
            "x",
            c("x", "version_id")
                .equals(("p", "version_id"))
                .and(c("x", "document_id").equals(("p", "document_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            c("d", "id").equals(("p", "document_id")),
        )
        .and_where(has(
            "private",
            "reservation_scope",
            "a",
            c("a", "route").eq("/rpc/reserve_organisation_contract"),
        ))
        .take()
}
