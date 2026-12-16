//! Read-only evidence for _supabase.sql, realtime.sql, jwt.sql and roles.sql.
//! Never return raw role rows, settings arrays, passwords or connection data.
use super::optional_services_dao::{catalog, scalar};
use sea_query::{Expr, ExprTrait, Func, JoinType, extension::postgres::PgFunc};
use std::io;

pub(super) fn probes(owner: &str, seconds: &str) -> io::Result<Vec<(&'static str, String)>> {
    if !(1..=63).contains(&owner.len())
        || !owner
            .bytes()
            .enumerate()
            .all(|(i, b)| b == b'_' || b.is_ascii_alphabetic() || (i > 0 && b.is_ascii_digit()))
    {
        return Err(io::Error::other("expected a simple PostgreSQL owner name"));
    }
    let ttl = seconds
        .parse::<u32>()
        .ok()
        .filter(|v| *v > 0 && v.to_string() == seconds)
        .ok_or_else(|| io::Error::other("expected a positive JWT lifetime in seconds"))?;
    let owned = |table, name, key, value: &'static str| {
        let q = catalog(table, "obj")
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_roles"),
                "r",
                Expr::col(("obj", key)).equals(("r", "oid")),
            )
            .and_where(Expr::col(("obj", name)).eq(value))
            .and_where(Expr::col(("r", "rolname")).eq(owner.to_owned()))
            .take();
        scalar(Expr::exists(q))
    };
    // A session override can mask a missing persistent database default.
    let saved = catalog("pg_db_role_setting", "s")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_database"),
            "d",
            Expr::col(("s", "setdatabase")).equals(("d", "oid")),
        )
        .and_where(Expr::col(("d", "datname")).eq("postgres"))
        .and_where(Expr::col(("s", "setrole")).eq(0))
        .and_where(
            Expr::val(format!("app.settings.jwt_exp={ttl}"))
                .eq(PgFunc::any(Expr::col(("s", "setconfig")))),
        )
        .take();
    let effective = Func::cust("pg_catalog.current_setting")
        .arg("app.settings.jwt_exp")
        .arg(true);
    let mut result = vec![
        (
            "system_database_owner",
            owned("pg_database", "datname", "datdba", "_supabase"),
        ),
        (
            "realtime_schema_owner",
            owned("pg_namespace", "nspname", "nspowner", "_realtime"),
        ),
        ("jwt_database_default", scalar(Expr::exists(saved))),
        (
            "jwt_effective",
            scalar(Expr::from(Func::if_null(effective, "")).eq(ttl.to_string())),
        ),
    ];
    for role in [
        "authenticator",
        "pgbouncer",
        "supabase_auth_admin",
        "supabase_functions_admin",
        "supabase_storage_admin",
    ] {
        let q = catalog("pg_roles", "r")
            .and_where(Expr::col(("r", "rolname")).eq(role))
            .and_where(Expr::col(("r", "rolcanlogin")).eq(true))
            .take();
        result.push((role, scalar(Expr::exists(q))));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_noncanonical_configuration_before_connecting() {
        for owner in ["", "9bad", "a b", "a.b", "a'", "a;", &"x".repeat(64)] {
            assert!(probes(owner, "3600").is_err());
        }
        for seconds in [
            "",
            "0",
            "00",
            "03600",
            "-1",
            "+1",
            "1.5",
            "3600 ",
            "4294967296",
        ] {
            assert!(probes("postgres", seconds).is_err());
        }
    }

    #[test]
    fn checks_persistent_and_effective_settings_without_exposing_secrets() {
        let checks = probes("supabase_admin", "3600").unwrap();
        assert_eq!(checks.len(), 9);
        let keys = checks
            .iter()
            .map(|(key, _)| key)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(keys.len(), checks.len());
        let sql = checks.iter().map(|(_, q)| q.as_str()).collect::<String>();
        for expected in [
            "pg_db_role_setting",
            "setrole",
            "app.settings.jwt_exp=3600",
            "current_setting",
            "rolcanlogin",
            "nspowner",
            "datdba",
        ] {
            assert!(sql.contains(expected));
        }
        for secret in ["rolpassword", "pg_authid", "jwt_secret", "pg_shadow"] {
            assert!(!sql.contains(secret));
        }
    }
}
