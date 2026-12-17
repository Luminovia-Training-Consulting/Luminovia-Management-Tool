use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn authorities() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .expr_as(role_exists("p", &["admin", "owner"]), "internal_admin")
        .expr_as(role_exists("p", &["admin"]), "premium_admin")
        .expr_as(permission_exists("p", "finance.gross.read", None), "gross")
        .expr_as(
            permission_exists("p", "organisations.manage", Some("management")),
            "management",
        )
        .expr_as(academy_admin(), "academy_admin")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .take()
}

fn role_exists(profile_alias: &'static str, roles: &[&str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "r")
            .and_where(Expr::col(("r", "user_id")).equals((profile_alias, "id")))
            .and_where(Expr::col(("r", "role")).is_in(roles.iter().copied()))
            .take(),
    )
}

fn permission_exists(
    profile_alias: &'static str,
    permission: &'static str,
    role: Option<&'static str>,
) -> Expr {
    let mut query = Query::select();
    query
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "g",
            Expr::col(("g", "role")).equals(("r", "role")),
        )
        .and_where(Expr::col(("r", "user_id")).equals((profile_alias, "id")))
        .and_where(Expr::col(("g", "permission")).eq(permission));
    if let Some(role) = role {
        query.and_where(Expr::col(("r", "role")).eq(role));
    }
    Expr::exists(query.take())
}

fn academy_admin() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "g",
                Expr::col(("g", "role")).equals(("r", "role")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id"))
                    .equals(("r", "user_id"))
                    .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
            )
            .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("r", "role")).eq("admin"))
            .and_where(Expr::col(("g", "permission")).eq("courses.manage"))
            .take(),
    )
}

pub(super) fn actor() -> SelectStatement {
    let internal = Expr::col(("i", "edition")).eq("internal");
    let jwt_role = Func::cust("pg_catalog.jsonb_extract_path_text")
        .arg(Func::cust("auth.jwt"))
        .arg("role");
    Query::select()
        .column(("a", "id"))
        .expr_as(internal.clone(), "internal")
        .column(("i", "installed_release"))
        .expr_as(
            Expr::case(internal.clone(), Expr::col(("a", "internal_admin")))
                .finally(Expr::col(("a", "academy_admin"))),
            "administrator",
        )
        .expr_as(
            internal
                .clone()
                .and(Expr::col(("a", "internal_admin")))
                .and(Expr::col(("a", "gross"))),
            "accounting",
        )
        .expr_as(
            Expr::col(("i", "edition"))
                .eq("internal")
                .and(Expr::col(("a", "premium_admin"))),
            "premium_admin",
        )
        .expr_as(
            Expr::col(("i", "edition"))
                .eq("internal")
                .and(Expr::col(("a", "management"))),
            "management",
        )
        .expr_as(setting_uuid("luminovia.integration_company"), "company")
        .expr_as(setting_uuid("luminovia.integration_key"), "target_key")
        .expr_as(
            setting_uuid("luminovia.integration_subscription"),
            "subscription",
        )
        .from_as(("private", "reader_identity"), "viewer")
        .join_as(
            JoinType::InnerJoin,
            ("private", "integration_authorities"),
            "a",
            Expr::col(("a", "id")).equals(("viewer", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("viewer", "operational")))
        .and_where(Expr::custom_keyword("CURRENT_USER").eq("authenticated"))
        .and_where(jwt_role.eq("authenticated"))
        .and_where(crate::commands::setting("request.method").eq("POST"))
        .and_where(path().is_in([
            "/rpc/company_integration_keys",
            "/rpc/issue_company_integration_key",
            "/rpc/issue_scoped_company_integration_key",
            "/rpc/revoke_company_integration_key",
            "/rpc/company_course_webhook_list",
            "/rpc/company_course_webhook_subscribe",
            "/rpc/company_accounting_webhook_subscribe",
            "/rpc/company_course_webhook_revoke",
            "/rpc/academy_subscribe_course_webhook",
            "/rpc/academy_revoke_course_webhook",
        ]))
        .and_where(
            Expr::col(("i", "edition"))
                .eq("internal")
                .or(Expr::col(("a", "academy_admin"))
                    .and(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
                    .and(
                        Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                            .gte(Expr::col(("i", "starts_at"))),
                    )
                    .and(
                        Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                            .lt(Expr::col(("i", "expires_at"))),
                    )),
        )
        .take()
}

pub(super) fn company() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "internal"),
            ("a", "installed_release"),
            ("a", "administrator"),
            ("a", "accounting"),
            ("a", "premium_admin"),
            ("a", "management"),
            ("a", "company"),
            ("a", "target_key"),
            ("a", "subscription"),
        ])
        .column(("o", "archived_at"))
        .expr_as(Expr::col(("i", "enabled")), "platform")
        .columns([
            ("p", "enabled"),
            ("p", "activation"),
            ("p", "webhook_access_epoch"),
            ("p", "version"),
        ])
        .from_as(("private", "integration_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("a", "company")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "company_premium_settings"),
            "p",
            Expr::col(("p", "organisation_id")).equals(("o", "id")),
        )
        .and_where(can_manage_company(Expr::col(("o", "id"))))
        .take()
}

pub(super) fn target() -> SelectStatement {
    Query::select()
        .column(("k", "organisation_id"))
        .from_as(("private", "company_integration_keys"), "k")
        .join_as(
            JoinType::InnerJoin,
            ("private", "integration_actor"),
            "a",
            Expr::col(("a", "target_key")).equals(("k", "id")),
        )
        .and_where(path().eq("/rpc/revoke_company_integration_key"))
        .and_where(Expr::col(("k", "purpose")).ne("academy-webhook"))
        .and_where(can_manage_company(Expr::col(("k", "organisation_id"))))
        .take()
}

fn can_manage_company(organisation: Expr) -> Expr {
    Expr::col(("a", "administrator"))
        .or(Expr::col(("a", "management")))
        .or(Expr::col(("a", "internal")).and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dashboard_memberships"), "m")
                .and_where(Expr::col(("m", "organisation_id")).eq(organisation))
                .take(),
        )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn integration_scope_keeps_admin_and_tenant_boundaries() {
        let authorities = authorities().to_string(PostgresQueryBuilder);
        assert!(authorities.contains("email_confirmed_at"));
        assert!(authorities.contains("finance.gross.read"));

        let actor = actor().to_string(PostgresQueryBuilder);
        assert!(actor.contains("integration_subscription"));
        assert!(actor.contains("company_course_webhook_subscribe"));
        assert!(actor.contains("licensed_release"));

        let company = company().to_string(PostgresQueryBuilder);
        assert!(company.contains("dashboard_memberships"));
        assert!(company.contains("company_premium_settings"));

        let target = target().to_string(PostgresQueryBuilder);
        assert!(target.contains("academy-webhook"));
        assert!(target.contains("revoke_company_integration_key"));
    }
}
