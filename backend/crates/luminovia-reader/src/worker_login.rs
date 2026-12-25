//! Installation preflight for dedicated logins that must explicitly SET ROLE.
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

use std::io;
pub(super) fn worker_session(login: &str) -> Expr {
    Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login.to_owned()).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq("service_role"))
        .and(crate::commands::setting("role").eq("service_role"))
}

pub(super) fn validate_login(login: &str) -> io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login.starts_with(|c: char| c.is_ascii_lowercase())
        || !login
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        || matches!(
            login,
            "anon"
                | "postgres"
                | "supabase_admin"
                | "authenticated"
                | "authenticator"
                | "service_role"
        )
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid file worker login",
        ));
    }

    Ok(())
}

fn restricted(login: &str, bypass_rls: bool) -> SelectStatement {
    let mut role = Query::select();
    role.expr(1)
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col(("r", "rolname")).eq(login.to_owned()))
        .and_where(Expr::col(("r", "rolcanlogin")));
    for flag in [
        "rolsuper",
        "rolinherit",
        "rolcreaterole",
        "rolcreatedb",
        "rolreplication",
    ] {
        role.and_where(Expr::col(("r", flag)).not());
    }
    let bypass = Expr::col(("r", "rolbypassrls"));
    role.and_where(if bypass_rls { bypass } else { bypass.not() });
    role
}

/// Dedicated workers may neither inherit nor delegate their role.
pub(super) fn standalone(login: &str) -> SelectStatement {
    isolated(login, false)
}

/// The removal executor must pass additional object-level checks before
/// receiving any grants. Never use this for ordinary service workers.
pub(super) fn removal(login: &str) -> SelectStatement {
    isolated(login, true)
}

fn isolated(login: &str, bypass_rls: bool) -> SelectStatement {
    let membership = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_auth_members"), "m")
        .and_where(
            Expr::col(("m", "member"))
                .equals(("r", "oid"))
                .or(Expr::col(("m", "roleid")).equals(("r", "oid"))),
        )
        .take();
    let mut role = restricted(login, bypass_rls);
    role.and_where(Expr::exists(membership).not());
    role
}

pub(super) fn webhook(login: &str) -> String {
    let mut role = standalone(login);
    for table in [
        "private.company_course_webhooks",
        "private.company_course_webhook_deliveries",
    ] {
        let direct = Func::cust("pg_catalog.has_table_privilege")
            .arg(Expr::col(("r", "oid")))
            .arg(table)
            .arg("SELECT,UPDATE,DELETE");
        role.and_where(Expr::from(direct).not());
    }
    let create = Func::cust("pg_catalog.has_schema_privilege")
        .arg(Expr::col(("r", "oid")))
        .arg("private")
        .arg("CREATE");
    role.and_where(Expr::from(create).not());
    crate::trigger_verification::role_check(login, Expr::exists(role))
}

fn eligible(login: &str) -> SelectStatement {
    let forbidden = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_auth_members"), "m")
        .and_where(Expr::col(("m", "member")).equals(("r", "oid")))
        .and_where(
            Expr::col(("m", "roleid"))
                .ne(Expr::val("service_role").cast_as("regrole"))
                .or(Expr::col(("m", "inherit_option")))
                .or(Expr::col(("m", "admin_option"))),
        )
        .take();
    let mut role = restricted(login, false);
    role.and_where(Expr::from(
        Func::cust("pg_catalog.pg_has_role")
            .arg(Expr::col(("r", "oid")))
            .arg("service_role")
            .arg("SET"),
    ))
    .and_where(Expr::exists(forbidden).not())
    .take()
}
pub(super) fn service(login: &str) -> String {
    crate::trigger_verification::role_check(login, Expr::exists(eligible(login)))
}
pub(super) fn mail(login: &str) -> String {
    let mut role = eligible(login);
    for (table, permissions) in [
        ("vault.decrypted_secrets", "SELECT"),
        ("vault.secrets", "UPDATE,INSERT,DELETE"),
    ] {
        let access = Func::cust("pg_catalog.has_table_privilege")
            .arg(Expr::col(("r", "oid")))
            .arg(table)
            .arg(permissions);
        role.and_where(Expr::from(access).not());
    }
    crate::trigger_verification::role_check(login, Expr::exists(role))
}
#[test]
fn mail_requires_the_service_boundary_and_denies_direct_vault_access() {
    let service = service("fixture_worker");
    let mail = mail("fixture_worker");
    for sql in [&service, &mail] {
        for guard in [
            "rolcanlogin",
            "rolsuper",
            "rolinherit",
            "rolcreaterole",
            "rolcreatedb",
            "rolreplication",
            "pg_has_role",
            "admin_option",
            "inherit_option",
            "regrole",
        ] {
            assert!(sql.contains(guard), "{guard}");
        }
    }
    assert_eq!(mail.matches("has_table_privilege").count(), 2);
    assert!(!service.contains("vault."));
}
