//! Private dispatcher. Signing material is available only for the currently
//! leased delivery. The queue never exposes the secret or destination.
use crate::commands::{setting, setting_uuid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    PostgresQueryBuilder, Query, SelectStatement,
    extension::postgres::PgBinOper,
};
use std::io::{self, Write};

fn column(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

fn scope(login: &str) -> Expr {
    let installed = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("installation_id").eq(setting_uuid("luminovia.webhook_installation")))
        .take();
    Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login.to_owned()).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and(Expr::exists(installed))
}

fn deliveries() -> SelectStatement {
    Query::select()
        .from_as(("private", "company_course_webhook_deliveries"), "d")
        .take()
}
fn pending() -> SelectStatement {
    deliveries()
        .join_as(
            InnerJoin,
            ("private", "company_course_webhooks"),
            "s",
            column("s", "id").equals(("d", "subscription_id")),
        )
        .and_where(column("d", "state").eq("pending"))
        .take()
}
fn secret() -> SelectStatement {
    pending()
        .columns([("d", "id"), ("s", "signing_secret")])
        .and_where(column("d", "id").eq(setting_uuid("luminovia.webhook_id")))
        .and_where(column("d", "lease_token").eq(setting_uuid("luminovia.webhook_lease")))
        .and_where(column("d", "available_at").gt(Func::cust("pg_catalog.clock_timestamp")))
        .take()
}
fn roles(actor: (&'static str, &'static str)) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .and_where(column("u", "user_id").equals(actor))
        .take()
}
fn permission(actor: (&'static str, &'static str), key: &'static str) -> SelectStatement {
    roles(actor)
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "permissions",
            column("permissions", "role").equals(("u", "role")),
        )
        .and_where(column("permissions", "permission").eq(key))
        .take()
}
fn facts() -> SelectStatement {
    let staff = column("u", "role").is_in(["owner", "admin"]);
    let issuer = roles(("p", "id")).and_where(staff.clone()).take();
    let admin = permission(("p", "id"), "courses.manage")
        .and_where(column("u", "role").eq("admin"))
        .take();
    let accounting = ("s", "accounting_issuer");
    let accounting_staff = roles(accounting)
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "actor",
            column("actor", "id")
                .equals(("u", "user_id"))
                .and(column("actor", "active")),
        )
        .and_where(staff)
        .take();
    let same_org = |alias| column(alias, "organisation_id").equals(("k", "organisation_id"));
    pending()
        .columns(
            [
                "id",
                "attempts",
                "available_at",
                "occurred_at",
                "state",
                "event_type",
                "event_id",
                "course_id",
                "invoice_id",
                "premium_version",
                "academy_release_commit",
            ]
            .map(|field| ("d", field)),
        )
        .columns([("s", "destination"), ("s", "integration_version")])
        .expr_as(column("s", "revoked_at"), "subscription_revoked")
        .column(("k", "organisation_id"))
        .expr_as(column("k", "revoked_at"), "key_revoked")
        .columns([("k", "expires_at"), ("k", "purpose")])
        .expr_as(column("k", "version"), "key_version")
        .expr_as(column("o", "archived_at"), "organisation_archived")
        .column(accounting)
        .expr_as(column("p", "active"), "issuer_active")
        .column(("a", "email_confirmed_at"))
        .expr_as(Expr::exists(issuer), "issuer_staff")
        .expr_as(Expr::exists(admin), "academy_admin")
        .expr_as(Expr::exists(accounting_staff), "accounting_staff")
        .expr_as(
            Expr::exists(permission(accounting, "finance.gross.read")),
            "accounting_read",
        )
        .expr_as(column("r", "id"), "linked_run")
        .column(("r", "published"))
        .expr_as(column("r", "archived_at"), "run_archived")
        .expr_as(column("v", "id"), "linked_invoice")
        .column(("i", "edition"))
        .expr_as(column("settings", "enabled"), "platform_lms")
        .expr_as(column("m", "enabled"), "premium_enabled")
        .columns([
            ("m", "activation"),
            ("m", "version"),
            ("m", "webhook_access_epoch"),
            ("ac", "release_commit"),
        ])
        .expr_as(
            column("l", "terms").binary(PgBinOper::CastJsonField, "release_commit"),
            "licensed_release",
        )
        .column(("l", "starts_at"))
        .expr_as(column("l", "expires_at"), "licence_end")
        .expr_as(
            column("l", "terms").binary(PgBinOper::GetJsonField, "modules"),
            "modules",
        )
        .join_as(
            InnerJoin,
            ("private", "company_integration_keys"),
            "k",
            column("k", "id").equals(("s", "integration_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            column("o", "id").equals(("k", "organisation_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            column("p", "id").equals(("k", "issued_by")),
        )
        .join_as(
            LeftJoin,
            ("auth", "users"),
            "a",
            column("a", "id").equals(("p", "id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            column("r", "id")
                .equals(("d", "course_id"))
                .and(same_org("r")),
        )
        .join_as(
            LeftJoin,
            ("private", "accounting_customer_invoices"),
            "v",
            column("v", "id")
                .equals(("d", "invoice_id"))
                .and(same_org("v")),
        )
        .join_as(
            LeftJoin,
            ("private", "company_premium_settings"),
            "m",
            same_org("m"),
        )
        .join_as(
            InnerJoin,
            ("private", "installation_identity"),
            "i",
            column("i", "singleton"),
        )
        .join_as(
            LeftJoin,
            ("private", "platform_lms_settings"),
            "settings",
            column("settings", "singleton").equals(("i", "singleton")),
        )
        .join_as(
            LeftJoin,
            ("private", "academy_course_access"),
            "ac",
            column("ac", "installation_id").equals(("i", "installation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "installation_verified_licence"),
            "l",
            column("l", "installation_id").equals(("i", "installation_id")),
        )
        .take()
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let preflight = crate::worker_login::webhook(login);
    writeln!(
        out,
        r#"{preflight};
 grant usage on schema private to "{login}";"#
    )?;
    let queue = deliveries()
        .columns(
            [
                "id",
                "subscription_id",
                "available_at",
                "occurred_at",
                "state",
                "lease_token",
                "attempts",
            ]
            .map(|field| ("d", field)),
        )
        .take();
    let expiry = Expr::from(
        Func::cust("NULLIF")
            .arg(setting("luminovia.webhook_expiry"))
            .arg(""),
    )
    .cast_as("timestamptz");
    let stale = deliveries()
        .columns([("d", "id"), ("d", "occurred_at")])
        .and_where(column("d", "occurred_at").lt(expiry))
        .take();
    for (name, mut query, grants) in [
        (
            "queue",
            queue,
            "select,update(available_at,state,lease_token,attempts)",
        ),
        ("stale", stale, "select,delete"),
        ("facts", facts(), "select"),
        ("secret", secret(), "select"),
    ] {
        let query = query
            .and_where(scope(login))
            .to_string(PostgresQueryBuilder);
        writeln!(
            out,
            r#"create or replace view private.webhook_{name} with(security_barrier=true) as
 {query};
 revoke all on private.webhook_{name} from public,anon,authenticated,service_role;
 grant {grants} on private.webhook_{name} to "{login}";"#
        )?;
    }
    super::delivery_events::install(out, login, false)
}

#[test]
fn signing_material_requires_a_live_exact_lease() {
    let sql = secret().to_string(PostgresQueryBuilder);
    for marker in [
        "webhook_id",
        "webhook_lease",
        "clock_timestamp",
        "pending",
        "signing_secret",
    ] {
        assert!(sql.contains(marker), "{marker}");
    }
    assert!(
        !facts()
            .to_string(PostgresQueryBuilder)
            .contains("signing_secret")
    );
}
