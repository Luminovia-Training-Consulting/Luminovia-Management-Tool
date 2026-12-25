//! Published assets omit scanner receipts. The command gate is scoped to
//! a trusted file processor with no user JWT and a separate actor binding.
use super::{Projection, commands::Commands};
use crate::commands::{Definition, path, scalar_field, setting_uuid, uid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};
use std::io::{self, Write};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("pwa_manifest", pwa_manifest()),
    built_view!("pwa_icons", pwa_icons()),
    built_view!("pwa_publisher", pwa_publisher()),
];

const PUBLISH_LOGO: &str = "/service/publish_academy_scanned_logo";
const PUBLISH_ICON: &str = "/service/publish_academy_scanned_pwa_icon";

pub(super) fn customer_edition() -> Expr {
    Expr::col(("i", "edition")).is_in(["customer-managed", "customer-self-hosted"])
}

fn pwa_manifest() -> SelectStatement {
    Query::select()
        .columns([
            ("icons", "version"),
            ("b", "name"),
            ("b", "short_name"),
            ("b", "theme_color"),
        ])
        .expr_as(Expr::col(("r", "name")), "release_name")
        .expr_as(Expr::col(("r", "short_name")), "release_short_name")
        .expr_as(Expr::col(("r", "theme_color")), "release_theme_color")
        .from_as(("private", "installation_identity"), "i")
        .join_as(
            InnerJoin,
            ("private", "installation_verified_licence"),
            "l",
            Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "academy_pdf_release_brand"),
            "r",
            Expr::col(("r", "installation_id"))
                .equals(("i", "installation_id"))
                .and(Expr::col(("r", "release_commit")).eq(
                    Expr::col(("l", "terms")).binary(PgBinOper::CastJsonField, "release_commit"),
                )),
        )
        .join_as(
            CrossJoin,
            ("private", "academy_public_branding"),
            "b",
            Expr::val(true),
        )
        .join_as(
            CrossJoin,
            ("private", "academy_pwa_icon"),
            "icons",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("i", "edition")).ne("internal"))
        .and_where(Expr::col(("b", "singleton")))
        .and_where(Expr::col(("icons", "singleton")))
        .and_where(Expr::col(("icons", "icon_192")).is_not_null())
        .and_where(path().eq("/rpc/academy_pwa_manifest"))
        .take()
}

fn pwa_icons() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "version"),
            ("p", "icon_192"),
            ("p", "icon_512"),
            ("p", "maskable_512"),
        ])
        .from_as(("private", "academy_pwa_icon"), "p")
        .join_as(
            CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("p", "singleton")))
        .and_where(customer_edition())
        .and_where(path().eq("/rpc/read_academy_pwa_icon"))
        .take()
}

fn pwa_publisher() -> SelectStatement {
    let now = Expr::from(Func::cust("pg_catalog.statement_timestamp"));
    let authorized_admin = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "r")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "rp",
                Expr::col(("rp", "role")).equals(("r", "role")),
            )
            .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("r", "role")).eq("admin"))
            .and_where(Expr::col(("rp", "permission")).eq("courses.manage"))
            .take(),
    );
    let customer = customer_edition()
        .and(Expr::col(("l", "installation_id")).is_not_null())
        .and(Expr::col(("a", "installation_id")).is_not_null())
        .and(
            Expr::col(("l", "terms"))
                .binary(PgBinOper::CastJsonField, "release_commit")
                .equals(("a", "release_commit")),
        )
        .and(
            now.clone()
                .gte(Expr::col(("l", "starts_at")))
                .and(now.lt(Expr::col(("l", "expires_at")))),
        )
        .and(path().is_in([PUBLISH_LOGO, PUBLISH_ICON]));
    let internal_logo = Expr::col(("i", "edition"))
        .eq("internal")
        .and(path().eq(PUBLISH_LOGO));
    Query::select()
        .columns([("p", "id"), ("i", "installation_id")])
        .from_as(("private", "installation_identity"), "i")
        .join_as(
            sea_query::JoinType::LeftJoin,
            ("private", "installation_verified_licence"),
            "l",
            Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            sea_query::JoinType::LeftJoin,
            ("private", "academy_course_access"),
            "a",
            Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .eq(setting_uuid("luminovia.pwa_actor"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(customer.or(internal_logo))
        .and_where(authorized_admin)
        .and_where(uid().is_null())
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let publisher = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "pwa_publisher"))
            .take(),
    );
    let actor_id = scalar_field("pwa_publisher", "id");
    let installation_id = scalar_field("pwa_publisher", "installation_id");
    let logo_route = path().eq(PUBLISH_LOGO);
    let icon_route = path().eq(PUBLISH_ICON);
    let audit = Expr::col("actor_id")
        .eq(actor_id.clone())
        .and(Expr::col("resource_id").is_null())
        .and(
            Expr::col("action")
                .eq("academy.logo.changed")
                .and(logo_route.clone())
                .or(Expr::col("action")
                    .eq("academy.pwa_icon.changed")
                    .and(icon_route.clone())),
        );
    let definitions: [Definition<Expr>; 6] = [
        (
            "installation",
            "installation_id",
            "private.installation_identity",
            Expr::col("singleton").and(Expr::col("installation_id").eq(installation_id)),
            "select,update(installation_id)",
        ),
        (
            "actor",
            "id",
            "public.profiles",
            Expr::col("id")
                .eq(actor_id.clone())
                .and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "roles",
            "role",
            "public.user_roles",
            Expr::col("user_id").eq(actor_id),
            "select,update(role)",
        ),
        (
            "logo",
            "version,png,scanner",
            "private.academy_public_logo",
            Expr::col("singleton").and(logo_route),
            "select(version),update(version,png,scanner)",
        ),
        (
            "icons",
            "version,icon_192,icon_512,maskable_512,scanners",
            "private.academy_pwa_icon",
            Expr::col("singleton").and(icon_route),
            "select(version),update(version,icon_192,icon_512,maskable_512,scanners)",
        ),
        (
            "audit",
            "actor_id,action,details",
            "public.audit_events",
            audit,
            "insert",
        ),
    ];
    c.install_built("pwa_publish_", publisher, &definitions)
}

#[test]
fn pwa_views_and_writer_keep_publish_actor_and_route_guards() {
    use sea_query::PostgresQueryBuilder;
    let manifest = pwa_manifest().to_string(PostgresQueryBuilder);
    let icons = pwa_icons().to_string(PostgresQueryBuilder);
    let publisher = pwa_publisher().to_string(PostgresQueryBuilder);
    assert!(manifest.contains("academy_pdf_release_brand"));
    assert!(manifest.contains("release_commit"));
    assert!(manifest.contains("academy_pwa_manifest"));
    assert!(icons.contains("customer-managed"));
    assert!(icons.contains("read_academy_pwa_icon"));
    assert!(publisher.contains("pwa_actor"));
    assert!(publisher.contains("email_confirmed_at"));
    assert!(publisher.contains("courses.manage"));
    assert!(publisher.contains("statement_timestamp"));

    let mut output = Vec::new();
    let mut access = Commands::new(&mut output, Some("pwa_writer_fixture"));
    commands(&mut access).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("academy.logo.changed"));
    assert!(sql.contains("academy.pwa_icon.changed"));
    assert!(sql.contains(r#""resource_id" IS NULL"#));
    assert!(sql.contains("update(version,icon_192,icon_512,maskable_512,scanners)"));
}
