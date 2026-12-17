//! Selected key and webhook capacity facts for integration administration.
use crate::commands::{path, scalar_field, setting};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn candidates() -> SelectStatement {
    Query::select()
        .columns([
            ("k", "id"),
            ("k", "version"),
            ("k", "purpose"),
            ("k", "issuer_authorized"),
        ])
        .expr_as(Expr::col(("k", "revoked_at")).is_not_null(), "revoked")
        .column(("k", "expires_at"))
        .from_as(("private", "integration_key_facts"), "k")
        .join_as(
            sea_query::JoinType::InnerJoin,
            ("private", "integration_company"),
            "a",
            Expr::col(("k", "id")).equals(("a", "target_key")),
        )
        .and_where(Expr::col(("a", "administrator")))
        .take()
}

pub(super) fn capacity() -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::col(("h", "integration_id")).eq(scalar_field("integration_actor", "target_key")),
            "same_key",
        )
        .expr_as(
            Expr::col(("h", "destination")).eq(setting("luminovia.integration_alias")),
            "same_alias",
        )
        .columns([
            ("h", "integration_version"),
            ("h", "revoked"),
            ("h", "accounting_events"),
            ("h", "accounting_authorized"),
            ("h", "purpose"),
            ("h", "version"),
            ("h", "expires_at"),
            ("h", "issuer_authorized"),
            ("h", "key_revoked"),
        ])
        .from_as(("private", "integration_hook_facts"), "h")
        .and_where(path().is_in([
            "/rpc/company_course_webhook_subscribe",
            "/rpc/company_accounting_webhook_subscribe",
            "/rpc/academy_subscribe_course_webhook",
        ]))
        .take()
}

#[test]
fn integration_capacity_keeps_selected_key_alias_and_route_scope() {
    use sea_query::PostgresQueryBuilder;
    let candidates = candidates().to_string(PostgresQueryBuilder);
    let capacity = capacity().to_string(PostgresQueryBuilder);
    assert!(candidates.contains("integration_company"));
    assert!(candidates.contains("administrator"));
    assert!(capacity.contains("same_key"));
    assert!(capacity.contains("same_alias"));
    assert!(capacity.contains("integration_alias"));
    assert!(capacity.contains("accounting_authorized"));
    assert!(capacity.contains("issuer_authorized"));
    assert!(capacity.contains("academy_subscribe_course_webhook"));
}
