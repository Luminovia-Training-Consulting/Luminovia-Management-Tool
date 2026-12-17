use crate::commands::{path, scalar_field};
use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn key_facts() -> SelectStatement {
    let issuer_authorized: Expr = Expr::case(
        Expr::col(("a", "internal")),
        Expr::col(("issuer", "internal_admin")),
    )
    .finally(Expr::col(("issuer", "academy_admin")))
    .into();
    Query::select()
        .columns([
            ("k", "id"),
            ("k", "label"),
            ("k", "created_at"),
            ("k", "expires_at"),
            ("k", "revoked_at"),
            ("k", "version"),
            ("k", "last_used_at"),
            ("k", "purpose"),
        ])
        .expr_as(issuer_authorized, "issuer_authorized")
        .from_as(("private", "integration_company"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_integration_keys"),
            "k",
            Expr::col(("k", "organisation_id")).equals(("a", "company")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "integration_authorities"),
            "issuer",
            Expr::col(("issuer", "id")).equals(("k", "issued_by")),
        )
        .take()
}

pub(super) fn keys() -> SelectStatement {
    let issuer_authorized: Expr = Expr::case(
        Expr::col(("a", "internal")).and(Expr::col(("a", "administrator"))),
        Expr::col(("k", "issuer_authorized")),
    )
    .into();
    Query::select()
        .columns([
            ("k", "id"),
            ("k", "label"),
            ("k", "created_at"),
            ("k", "expires_at"),
            ("k", "revoked_at"),
            ("k", "version"),
            ("k", "last_used_at"),
            ("k", "purpose"),
        ])
        .expr_as(issuer_authorized, "issuer_authorized")
        .from_as(("private", "integration_key_facts"), "k")
        .join_as(
            JoinType::CrossJoin,
            ("private", "integration_company"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("k", "purpose")).ne("academy-webhook"))
        .take()
}

pub(super) fn hook_facts() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "integration_id"),
            ("s", "integration_version"),
            ("s", "destination"),
            ("s", "created_at"),
            ("s", "premium_events"),
        ])
        .expr_as(Expr::col(("s", "revoked_at")).is_not_null(), "revoked")
        .expr_as(
            Expr::col(("s", "accounting_issuer")).is_not_null(),
            "accounting_events",
        )
        .expr_as(
            Expr::col(("issuer", "internal_admin")).and(Expr::col(("issuer", "gross"))),
            "accounting_authorized",
        )
        .columns([
            ("k", "label"),
            ("k", "purpose"),
            ("k", "version"),
            ("k", "expires_at"),
            ("k", "issuer_authorized"),
        ])
        .expr_as(Expr::col(("k", "revoked_at")).is_not_null(), "key_revoked")
        .from_as(("private", "integration_key_facts"), "k")
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_course_webhooks"),
            "s",
            Expr::col(("s", "integration_id")).equals(("k", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "integration_authorities"),
            "issuer",
            Expr::col(("issuer", "id")).equals(("s", "accounting_issuer")),
        )
        .and_where(scalar_field("integration_company", "administrator"))
        .take()
}

pub(super) fn hooks() -> SelectStatement {
    Query::select()
        .column(("h", Asterisk))
        .from_as(("private", "integration_hook_facts"), "h")
        .and_where(
            Expr::col(("h", "accounting_events"))
                .not()
                .or(scalar_field("integration_company", "accounting")),
        )
        .take()
}

pub(super) fn deliveries() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "subscription_id"),
            ("d", "id"),
            ("d", "event_id"),
            ("d", "event_type"),
            ("d", "occurred_at"),
            ("d", "attempts"),
            ("d", "state"),
            ("d", "available_at"),
            ("d", "premium_version"),
            ("d", "academy_release_commit"),
        ])
        .from_as(("private", "company_course_webhook_deliveries"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("private", "integration_hooks"),
            "h",
            Expr::col(("h", "id")).equals(("d", "subscription_id")),
        )
        .and_where(path().eq("/rpc/company_course_webhook_list"))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn integration_facts_keep_issuer_and_accounting_gates() {
        let key = key_facts().to_string(PostgresQueryBuilder);
        assert!(key.contains("issuer_authorized"));
        assert!(key.contains("academy_admin"));
        let keys = keys().to_string(PostgresQueryBuilder);
        assert!(keys.contains("academy-webhook"));
        assert!(keys.contains("integration_company"));
        let hook = hook_facts().to_string(PostgresQueryBuilder);
        assert!(hook.contains("accounting_authorized"));
        assert!(hook.contains("accounting_events"));
        assert!(hook.contains("integration_company"));
        let hooks = hooks().to_string(PostgresQueryBuilder);
        assert!(hooks.contains("NOT \"h\".\"accounting_events\""));
        assert!(hooks.contains("accounting"));
        assert!(
            deliveries()
                .to_string(PostgresQueryBuilder)
                .contains("company_course_webhook_list")
        );
    }
}
