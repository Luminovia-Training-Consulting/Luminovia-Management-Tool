//! Public reads expose only published, installation-specific settings.
//! The PWA probe never grants access to the icon or scanner bytes.
use super::{Projection, commands::Commands};

mod built {
    use super::super::commands::{Commands, Definition, path, uid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn installation() -> SelectStatement {
        Query::select()
            .columns([("i", "installation_id"), ("i", "edition")])
            .from_as(("private", "installation_identity"), "i")
            .and_where(Expr::col(("i", "singleton")))
            .and_where(path().is_in([
                "/rpc/academy_public_branding",
                "/rpc/academy_public_brand_links",
                "/rpc/academy_public_logo",
                "/rpc/academy_pwa_icon",
            ]))
            .and_where(
                Expr::col(("i", "edition"))
                    .ne("internal")
                    .or(uid().is_null())
                    .or(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from(("private", "reader_identity"))
                            .and_where(Expr::col("operational").or(Expr::col("participant")))
                            .take(),
                    )),
            )
            .take()
    }

    pub(super) fn name() -> SelectStatement {
        projection_base(
            "academy_public_branding",
            "/rpc/academy_public_branding",
            Expr::col(("i", "edition"))
                .ne("internal")
                .or(Expr::col(("b", "version"))
                    .gt(0)
                    .or(Expr::col(("b", "name")).is_not_null())),
        )
        .columns([("b", "name"), ("b", "short_name"), ("b", "theme_color")])
        .take()
    }

    pub(super) fn links() -> SelectStatement {
        projection_base(
            "academy_public_brand_links",
            "/rpc/academy_public_brand_links",
            Expr::col(("i", "edition")).ne("internal"),
        )
        .columns([
            ("b", "support_url"),
            ("b", "privacy_url"),
            ("b", "legal_url"),
            ("b", "terms_url"),
        ])
        .take()
    }

    fn projection_base(table: &'static str, route: &'static str, edition: Expr) -> SelectStatement {
        let mut query = Query::select();
        query
            .columns([("i", "installation_id"), ("b", "version")])
            .from_as(("private", "branding_installation"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", table),
                "b",
                Expr::col(("b", "singleton")),
            )
            .and_where(edition)
            .and_where(path().eq(route));
        query
    }

    pub(super) fn logo() -> SelectStatement {
        projection_base(
            "academy_public_logo",
            "/rpc/academy_public_logo",
            crate::pwa::customer_edition().or(Expr::col(("i", "edition")).eq("internal").and(
                Expr::col(("b", "version"))
                    .gt(0)
                    .or(Expr::col(("b", "png")).is_not_null()),
            )),
        )
        .column(("b", "png"))
        .take()
    }

    pub(super) fn icon() -> SelectStatement {
        projection_base(
            "academy_pwa_icon",
            "/rpc/academy_pwa_icon",
            crate::pwa::customer_edition(),
        )
        .expr_as(Expr::col(("b", "icon_192")).is_not_null(), "custom")
        .take()
    }

    pub(super) fn admin() -> SelectStatement {
        let academy_admin = Expr::col(("i", "edition"))
            .ne("internal")
            .and(Expr::col(("act", "admin")))
            .and(Expr::col(("act", "operational")))
            .and(
                Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                    .lt(Expr::col(("act", "expires_at"))),
            )
            .and(path().is_in([
                "/rpc/save_academy_public_branding",
                "/rpc/save_academy_public_brand_links",
            ]));
        let internal = Expr::col(("i", "edition"))
            .eq("internal")
            .and(Expr::col(("a", "operational")))
            .and(path().eq("/rpc/save_academy_public_branding"))
            .and(crate::reader_scope::confirmed_course_admin(("a", "id")));
        Query::select()
            .columns([("a", "id"), ("i", "installation_id")])
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "installation_identity"),
                "i",
                Expr::col(("i", "singleton")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "academy_actor"),
                "act",
                Expr::col(("act", "id")).equals(("a", "id")),
            )
            .and_where(academy_admin.or(internal))
            .take()
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let audit_route = path();
        let audit_action = Expr::col("action");
        let permission = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "branding_admin"))
                .take(),
        );
        let definitions: [Definition<Expr>; 6] = [
            (
                "installation",
                "installation_id",
                "private.installation_identity",
                Expr::col("singleton").and(
                    Expr::col("edition")
                        .ne("internal")
                        .or(path().eq("/rpc/save_academy_public_branding")),
                ),
                "select,update(installation_id)",
            ),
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
                "name",
                "version,name,short_name,theme_color",
                "private.academy_public_branding",
                Expr::col("singleton").and(path().eq("/rpc/save_academy_public_branding")),
                "select,update(version,name,short_name,theme_color)",
            ),
            (
                "links",
                "version,support_url,privacy_url,legal_url,terms_url",
                "private.academy_public_brand_links",
                Expr::col("singleton").and(path().eq("/rpc/save_academy_public_brand_links")),
                "select,update(version,support_url,privacy_url,legal_url,terms_url)",
            ),
            (
                "audit",
                "actor_id,action,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("resource_id").is_null())
                    .and(
                        audit_route
                            .clone()
                            .eq("/rpc/save_academy_public_branding")
                            .and(audit_action.clone().eq("academy.branding.changed"))
                            .or(audit_route
                                .eq("/rpc/save_academy_public_brand_links")
                                .and(audit_action.eq("academy.brand_links.changed"))),
                    ),
                "insert",
            ),
        ];
        c.install_built("branding_edit_", permission, &definitions)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn public_branding_views_keep_route_and_edition_fences() {
            let installation = installation().to_string(PostgresQueryBuilder);
            assert!(installation.contains("request.path"));
            assert!(installation.contains("reader_identity"));
            let logo = logo().to_string(PostgresQueryBuilder);
            assert!(logo.contains("customer-managed"));
            assert!(logo.contains("academy_public_logo"));
            let icon = icon().to_string(PostgresQueryBuilder);
            assert!(icon.contains("icon_192"));
            assert!(icon.contains("AS \"custom\""));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("branding_installation", built::installation()),
    built_view!("branding_name", built::name()),
    built_view!("branding_links", built::links()),
    built_view!("branding_logo", built::logo()),
    built_view!("branding_icon", built::icon()),
    built_view!("branding_admin", built::admin()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    built::commands(c)
}
