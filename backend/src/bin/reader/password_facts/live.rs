//! Live password transition facts for a reserved identity target.
use crate::commands::distinct;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, WithClause,
};

fn operations() -> SelectStatement {
    let mut creation = Query::select()
        .columns([("s", "target"), ("r", "email"), ("r", "created_at")])
        .expr_as(Expr::val("password").cast_as("text"), "mode")
        .from_as(("private", "identity_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "account_creation_requests"),
            "r",
            Expr::col(("s", "op"))
                .eq("creation")
                .and(Expr::col(("r", "id")).equals(("s", "request_id")))
                .and(Expr::col(("r", "actor_id")).equals(("s", "actor"))),
        )
        .and_where(Expr::col(("r", "status")).eq("reserved"))
        .and_where(Expr::col(("r", "auth_user_id")).is_null())
        .and_where(Expr::col(("s", "actor")).ne(Expr::col(("s", "target"))))
        .take();
    creation.union(
        sea_query::UnionType::All,
        Query::select()
            .columns([("s", "target"), ("r", "email"), ("r", "created_at")])
            .expr_as(Expr::val("invite").cast_as("text"), "mode")
            .from_as(("private", "identity_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "invitation_requests"),
                "r",
                Expr::col(("s", "op"))
                    .eq("invitation")
                    .and(Expr::col(("r", "id")).equals(("s", "request_id")))
                    .and(Expr::col(("s", "invitation")).equals(("r", "id")))
                    .and(Expr::col(("r", "actor_id")).equals(("s", "actor"))),
            )
            .and_where(Expr::col(("r", "status")).eq("reserved"))
            .and_where(Expr::col(("r", "auth_user_id")).is_null())
            .and_where(Expr::col(("s", "actor")).ne(Expr::col(("s", "target"))))
            .take(),
    );
    creation.union(
        sea_query::UnionType::All,
        Query::select()
            .columns([("s", "target"), ("r", "email"), ("r", "created_at")])
            .expr_as(Expr::col(("r", "mode")).cast_as("text"), "mode")
            .from_as(("private", "identity_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "academy_account_requests"),
                "r",
                Expr::col(("s", "op"))
                    .eq("academy")
                    .and(Expr::col(("r", "id")).equals(("s", "request_id")))
                    .and(Expr::col(("r", "actor_id")).equals(("s", "actor")))
                    .and(Expr::col(("r", "installation_id")).equals(("s", "installation_id"))),
            )
            .and_where(Expr::col(("r", "status")).eq("reserved"))
            .and_where(Expr::col(("r", "user_id")).is_null())
            .and_where(Expr::col(("s", "actor")).ne(Expr::col(("s", "target"))))
            .take(),
    );
    creation
}

pub(super) fn statement() -> SelectStatement {
    let mut operations = CommonTableExpression::new()
        .table_name("operations")
        .query(operations())
        .to_owned();
    operations.columns(["target", "email", "reserved_at", "mode"]);
    let json_temporary = Expr::col(("u", "raw_app_meta_data"))
        .binary(PgBinOper::GetJsonField, "portal_temporary_password");
    let mut query = Query::select()
        .columns([("r", "target"), ("r", "mode")])
        .expr_as(Expr::col(("u", "created_at")), "registered_at")
        .column(("r", "reserved_at"))
        .expr_as(
            Expr::col(("u", "email_confirmed_at")).is_not_null(),
            "confirmed",
        )
        .expr_as(Expr::col(("u", "invited_at")).is_not_null(), "invited")
        .expr_as(
            Expr::from(
                sea_query::Func::cust("NULLIF")
                    .arg(Expr::col(("u", "encrypted_password")))
                    .arg(""),
            )
            .is_not_null(),
            "password_present",
        )
        .expr_as(
            distinct(json_temporary, Expr::val("true").cast_as("jsonb")).not(),
            "temporary",
        )
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "account_password_setup"), "p")
                    .and_where(Expr::col(("p", "user_id")).equals(("r", "target")))
                    .take(),
            ),
            "pending",
        )
        .from_as("operations", "r")
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("r", "target")).and(
                Expr::from(
                    sea_query::Func::cust("pg_catalog.lower").arg(Expr::col(("u", "email"))),
                )
                .eq(Expr::col(("r", "email"))),
            ),
        )
        .take();
    query.with_cte(WithClause::new().cte(operations).to_owned());
    query
}

#[test]
fn live_facts_are_restricted_to_reserved_operations_and_preserve_json_null_semantics() {
    let sql = statement().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("WITH \"operations\""));
    assert_eq!(sql.matches("UNION ALL").count(), 2);
    assert!(sql.contains("\"auth\".\"users\""));
    assert!(sql.contains("\"auth_user_id\" IS NULL"));
    assert!(sql.contains("\"user_id\" IS NULL"));
    assert!(sql.contains("IS DISTINCT FROM"));
    assert!(sql.contains("portal_temporary_password"));
    assert!(sql.contains("lower"));
}
