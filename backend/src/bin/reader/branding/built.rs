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
                        .and_where(Expr::col("operational"))
                        .take(),
                )),
        )
        .take()
}

pub(super) fn name() -> SelectStatement {
    projection_base(
        "academy_public_branding",
        "/rpc/academy_public_branding",
        Expr::col(("i", "edition")).ne("internal"),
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
        crate::pwa::customer_edition(),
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
    Query::select()
        .columns([("a", "id"), ("i", "installation_id")])
        .from_as(("private", "academy_actor"), "a")
        .from_as(("private", "installation_identity"), "i")
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("a", "admin")))
        .and_where(Expr::col(("a", "operational")))
        .and_where(
            Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                .lt(Expr::col(("a", "expires_at"))),
        )
        .and_where(path().is_in([
            "/rpc/save_academy_public_branding",
            "/rpc/save_academy_public_brand_links",
        ]))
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
            Expr::col("singleton").and(Expr::col("edition").ne("internal")),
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
