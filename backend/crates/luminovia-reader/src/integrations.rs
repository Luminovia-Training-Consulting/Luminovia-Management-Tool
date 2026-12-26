//! Human administration only. No delivery payloads, worker leases, key
//! hashes or signing secrets are selected by these projections.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, Query};

mod capacity {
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
                Expr::col(("h", "integration_id"))
                    .eq(scalar_field("integration_actor", "target_key")),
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
}
mod facts {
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
}
mod hooks {
    use crate::commands::{Commands, filtered_member, member, path, scalar_field, setting, uid};
    use sea_query::{Expr, ExprTrait, Func, Query};
    use std::io::{self, Write};

    const ACADEMY_SUBSCRIBE: &str = "/rpc/academy_subscribe_course_webhook";
    const ACADEMY_REVOKE: &str = "/rpc/academy_revoke_course_webhook";
    const ACCOUNTING_SUBSCRIBE: &str = "/rpc/company_accounting_webhook_subscribe";
    const COMPANY: &str = "integration_company";

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let admin = || Expr::col("administrator");
        let internal = || Expr::col("internal");
        let active = || Expr::col("archived_at").is_null();

        let active_company = Expr::from(
            Query::select()
                .column("company")
                .from(("private", COMPANY))
                .and_where(active())
                .take(),
        );
        c.install_built(
        "integration_academy_",
        super::company(admin().and(internal().not())),
        &[
            (
                "create",
                "id,organisation_id,label,secret_hash,issued_by,expires_at,purpose",
                "private.company_integration_keys",
                path()
                    .eq(ACADEMY_SUBSCRIBE)
                    .and(Expr::col("organisation_id").eq(active_company))
                    .and(Expr::col("issued_by").eq(uid()))
                    .and(Expr::col("purpose").eq("academy-webhook")),
                "select(id),insert(organisation_id,label,secret_hash,issued_by,expires_at,purpose)",
            ),
            (
                "revoke",
                "id,version,revoked_at",
                "private.company_integration_keys",
                path()
                    .eq(ACADEMY_REVOKE)
                    .and(Expr::col("purpose").eq("academy-webhook"))
                    .and(super::selected_key()),
                "select,update(version,revoked_at)",
            ),
        ],
    )?;

        let subscribe_path = internal()
            .not()
            .and(path().eq(ACADEMY_SUBSCRIBE))
            .or(internal().and(path().eq("/rpc/company_course_webhook_subscribe")))
            .or(Expr::col("accounting").and(path().eq(ACCOUNTING_SUBSCRIBE)));
        let purpose = Expr::case(scalar_field(COMPANY, "internal"), "course-index")
            .finally("academy-webhook");
        let eligible = Query::select()
            .columns(["id", "version"])
            .from(("private", "integration_candidates"))
            .and_where(Expr::col("issuer_authorized"))
            .and_where(Expr::col("revoked").not())
            .and_where(Expr::col("expires_at").gt(Func::cust("pg_catalog.statement_timestamp")))
            .and_where(Expr::col("purpose").eq(purpose))
            .take();
        let premium = Expr::from(
            Query::select()
                .expr(
                    internal().not().or(Expr::col("premium_admin")
                        .and(Expr::col("platform"))
                        .and(Expr::col("enabled"))
                        .and(Expr::col("activation"))),
                )
                .from(("private", COMPANY))
                .take(),
        );
        let issuer = Expr::col("accounting_issuer")
            .is_null()
            .and(path().ne(ACCOUNTING_SUBSCRIBE))
            .or(Expr::col("accounting_issuer")
                .eq(uid())
                .and(path().eq(ACCOUNTING_SUBSCRIBE))
                .and(scalar_field(COMPANY, "accounting")));
        let hook = Expr::tuple([
            Expr::col("integration_id"),
            Expr::col("integration_version"),
        ])
        .in_subquery(eligible)
        .and(Expr::col("premium_events").not().or(premium))
        .and(Expr::col("destination").eq(setting("luminovia.integration_alias")))
        .and(issuer);
        c.install_built("integration_subscribe_",super::company(admin().and(active()).and(subscribe_path)),&[
        ("key","id","private.company_integration_keys",super::selected_key(),"select,update(id)"),
        ("hook","id,integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer","private.company_course_webhooks",hook,"select(id),insert(integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer)"),
    ])?;
        let cancel_path = internal()
            .and(path().eq("/rpc/company_course_webhook_revoke"))
            .or(internal().not().and(path().eq(ACADEMY_REVOKE)));
        c.install_built(
            "integration_cancel_",
            super::company(admin().and(cancel_path)),
            &[
                (
                    "hook",
                    "id,revoked_at",
                    "private.company_course_webhooks",
                    Expr::col("id")
                        .eq(scalar_field(COMPANY, "subscription"))
                        .and(member("id", "integration_hooks", "id")),
                    "select,update(revoked_at)",
                ),
                (
                    "deliveries",
                    "subscription_id,state,lease_token",
                    "private.company_course_webhook_deliveries",
                    filtered_member(
                        "subscription_id",
                        "integration_cancel_hook",
                        "id",
                        Expr::col("revoked_at").is_not_null(),
                    ),
                    "select(subscription_id,state),update(state,lease_token)",
                ),
            ],
        )?;
        c.install_built(
            "integration_dlq_",
            super::company(admin().and(path().eq("/rpc/company_course_webhook_list"))),
            &[(
                "deliveries",
                "id,subscription_id,state,attempts,lease_token,available_at",
                "private.company_course_webhook_deliveries",
                member("subscription_id", "integration_hooks", "id")
                    .and(Expr::col("state").is_in(["failed", "pending"])),
                "select(id,subscription_id,state),update(state,attempts,lease_token,available_at)",
            )],
        )
    }
}
mod keys {
    use crate::commands::{Commands, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let allowed_key = super::selected_key().and(Expr::col("purpose").ne("academy-webhook"));
        let audit = Expr::col("action")
            .is_in([
                "integration.created",
                "integration.rotated",
                "integration.revoked",
            ])
            .and(member("resource_id", "integration_keys", "id"))
            .or(Expr::col("action")
                .is_in(["integration.webhook_created", "integration.webhook_revoked"])
                .and(member("resource_id", "integration_hooks", "id")));
        c.install_built(
            "integration_lock_",
            super::company(Expr::val(true)),
            &[
                (
                    "actor",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "role",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()),
                    "select,update(role)",
                ),
                (
                    "academy",
                    "singleton",
                    "private.installation_identity",
                    Expr::col("singleton")
                        .and(Expr::col("edition").ne("internal"))
                        .and(scalar_field("integration_company", "administrator")),
                    "select,update(singleton)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    Expr::col("id").eq(scalar_field("integration_company", "company")),
                    "select,update(id)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id").eq(uid()).and(audit),
                    "insert",
                ),
            ],
        )?;
        c.install_built(
        "integration_manage_",
        super::company(Expr::col("archived_at").is_null()).and(path().is_in(["/rpc/issue_company_integration_key", "/rpc/issue_scoped_company_integration_key"])),
        &[
            ("create","id,organisation_id,label,secret_hash,issued_by,expires_at,purpose,version","private.company_integration_keys",
            Expr::col("organisation_id").eq(scalar_field("integration_company","company")).and(Expr::col("issued_by").eq(uid())).and(Expr::col("purpose").is_in(["course-index","course-enrolment","course-report"])),
            "select(id,version),insert(organisation_id,label,secret_hash,issued_by,expires_at,purpose)"),
            ("rotate","id,version,revoked_at,purpose,label,secret_hash,issued_by,expires_at,window_requests,window_started_at","private.company_integration_keys",allowed_key.clone(),"select(id,version,revoked_at,purpose),update(label,secret_hash,issued_by,expires_at,version,window_requests,window_started_at)"),
        ],
    )?;
        c.install_built(
            "integration_revoke_",
            path().eq("/rpc/revoke_company_integration_key"),
            &[(
                "key",
                "id,version,revoked_at",
                "private.company_integration_keys",
                allowed_key,
                "select,update(version,revoked_at)",
            )],
        )
    }
}
mod scope {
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
                        .and(
                            Expr::col(("i", "licensed_release")).equals(("i", "installed_release")),
                        )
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
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("integration_authorities", scope::authorities()),
    built_view!("integration_actor", scope::actor()),
    built_view!("integration_company", scope::company()),
    built_view!("integration_target", scope::target()),
    built_view!("integration_key_facts", facts::key_facts()),
    built_view!("integration_keys", facts::keys()),
    built_view!("integration_hook_facts", facts::hook_facts()),
    built_view!("integration_hooks", facts::hooks()),
    built_view!("integration_deliveries", facts::deliveries()),
    built_view!("integration_candidates", capacity::candidates()),
    built_view!("integration_capacity", capacity::capacity()),
];

fn company(condition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "integration_company"))
            .and_where(condition)
            .take(),
    )
}

fn selected_key() -> Expr {
    Expr::tuple([Expr::col("organisation_id"), Expr::col("id")]).eq(Expr::from(
        Query::select()
            .columns(["company", "target_key"])
            .from(("private", "integration_company"))
            .take(),
    ))
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    keys::commands(c)?;
    hooks::commands(c)
}

#[test]
fn command_grants_keep_secrets_write_only_and_pin_the_candidate() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("integration_test"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("grant select(id,version),insert(organisation_id,label,secret_hash,issued_by,expires_at,purpose) on private.integration_manage_create"));
    assert!(sql.contains("grant select(id),insert(integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer) on private.integration_subscribe_hook"));
    assert!(sql.contains("grant select(id,subscription_id,state),update(state,attempts,lease_token,available_at) on private.integration_dlq_deliveries"));
    assert!(sql.contains("integration_candidates"));
    assert!(sql.contains("issuer_authorized"));
    assert!(sql.contains("luminovia.integration_alias"));
}
