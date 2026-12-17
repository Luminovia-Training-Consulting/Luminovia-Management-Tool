use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    let avatar_version = Query::select()
        .columns([
            ("v", "id"),
            ("v", "mime_type"),
            ("v", "size_bytes"),
            ("d", "owner_id"),
        ])
        .from_as(("public", "document_versions"), "v")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "kind")).eq("avatar"))
                .and(Expr::col(("d", "scope")).eq("personal"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .take();
    let options = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "account_options"))
            .take(),
    );
    Query::select()
        .column(("p", "id"))
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([("v", "mime_type"), ("v", "size_bytes"), ("a", "updated_at")])
        .from_as(("private", "profile_people"), "p")
        .join_as(
            JoinType::LeftJoin,
            ("public", "profile_avatars"),
            "a",
            Expr::col(("a", "user_id")).equals(("p", "id")),
        )
        .join_subquery(
            JoinType::LeftJoin,
            avatar_version,
            "v",
            Expr::col(("v", "id"))
                .equals(("a", "document_version_id"))
                .and(Expr::col(("v", "owner_id")).equals(("p", "id"))),
        )
        .and_where(options)
        .take()
}

#[test]
fn picture_metadata_keeps_the_avatar_timestamp_when_version_is_unavailable() {
    let sql = statement().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.starts_with(r#"SELECT "p"."id", "v"."id" AS "version_id", "v"."mime_type", "v"."size_bytes", "a"."updated_at""#));
    assert_eq!(sql.matches("LEFT JOIN").count(), 2);
    assert!(sql.contains(r#""v"."owner_id" = "p"."id""#));
    assert!(sql.contains(r#""v"."sha256" IS NOT NULL"#));
    assert!(sql.contains("account_options"));
}
