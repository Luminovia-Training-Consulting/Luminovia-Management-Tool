//! Fetch only login metadata. Password verifiers never leave PostgreSQL.
use super::json_rows;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeSet, io};

const SYSTEM: [&str; 2] = ["postgres", "supabase_admin"];
const RESERVED: [&str; 4] = ["anon", "authenticated", "authenticator", "service_role"];
const MAX_GRANTS: usize = 1024;
fn refused() -> io::Error {
    io::Error::other("invalid database login policy")
}

pub(super) fn check_logins(names: &[String]) -> io::Result<()> {
    if !(1..=24).contains(&names.len())
        || names.iter().collect::<BTreeSet<_>>().len() != names.len()
        || names.iter().any(|name| {
            !(1..=63).contains(&name.len())
                || !name.as_bytes()[0].is_ascii_lowercase()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                || name.starts_with("pg_")
                || SYSTEM.contains(&name.as_str())
                || RESERVED.contains(&name.as_str())
        })
    {
        return Err(refused());
    }
    Ok(())
}

pub(super) fn queries(names: &[String]) -> Vec<SelectStatement> {
    let accounts = Query::select()
        .columns([
            "rolname",
            "rolcanlogin",
            "rolsuper",
            "rolcreatedb",
            "rolcreaterole",
            "rolreplication",
            "rolinherit",
            "rolbypassrls",
        ])
        .expr_as(Expr::col("rolpassword").like("SCRAM-SHA-256$%"), "scram")
        .expr_as(
            Expr::col("rolvaliduntil")
                .is_null()
                .or(Expr::col("rolvaliduntil").gt(Func::cust("pg_catalog.now"))),
            "valid",
        )
        .expr_as(
            Func::cust("pg_catalog.has_database_privilege")
                .arg(Expr::col("oid"))
                .arg(Func::cust("pg_catalog.current_database"))
                .arg("CONNECT"),
            "connect",
        )
        .from(("pg_catalog", "pg_authid"))
        .and_where(
            Expr::col("rolname").is_in(SYSTEM.into_iter().chain(names.iter().map(String::as_str))),
        )
        .take();
    let grants = Query::select()
        .expr_as(Expr::col(("parent", "rolname")), "parent")
        .expr_as(Expr::col(("child", "rolname")), "child")
        .columns(["admin_option", "inherit_option", "set_option"])
        .from_as(("pg_catalog", "pg_auth_members"), "membership")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_roles"),
            "parent",
            Expr::col(("parent", "oid")).equals(("membership", "roleid")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_roles"),
            "child",
            Expr::col(("child", "oid")).equals(("membership", "member")),
        )
        .and_where(
            Expr::col(("parent", "rolname"))
                .is_in(names.iter().cloned())
                .or(Expr::col(("child", "rolname")).is_in(names.iter().cloned())),
        )
        .limit((MAX_GRANTS + 1) as u64)
        .take();
    vec![json_rows(accounts), json_rows(grants)]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    rolname: String,
    rolcanlogin: bool,
    rolsuper: bool,
    rolcreatedb: bool,
    rolcreaterole: bool,
    rolreplication: bool,
    rolinherit: bool,
    rolbypassrls: bool,
    scram: bool,
    valid: bool,
    connect: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    parent: String,
    child: String,
    admin_option: bool,
    inherit_option: bool,
    set_option: bool,
}

pub(super) fn validate(data: &[Value], names: &[String]) -> io::Result<()> {
    let [accounts, grants] = data else {
        return Err(refused());
    };
    let accounts: Vec<Account> = Deserialize::deserialize(accounts).map_err(|_| refused())?;
    let grants: Vec<Grant> = Deserialize::deserialize(grants).map_err(|_| refused())?;
    let mut required = SYSTEM
        .into_iter()
        .chain(names.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    for role in accounts {
        if !required.remove(role.rolname.as_str())
            || !role.rolcanlogin
            || !role.scram
            || !role.valid
            || !role.connect
            || (!SYSTEM.contains(&role.rolname.as_str())
                && (role.rolsuper
                    || role.rolcreatedb
                    || role.rolcreaterole
                    || role.rolreplication
                    || role.rolinherit
                    || role.rolbypassrls))
        {
            return Err(refused());
        }
    }
    if !required.is_empty()
        || grants.len() > MAX_GRANTS
        || grants.iter().any(|grant| {
            !names.contains(&grant.child)
                || !matches!(grant.parent.as_str(), "service_role" | "authenticated")
                || grant.admin_option
                || grant.inherit_option
                || !grant.set_option
        })
    {
        return Err(refused());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_dedicated_unique_names() {
        for n in [
            "",
            "pg_system",
            "postgres",
            "supabase_admin",
            "anon",
            "service_role",
            "9x",
            "bad-role",
            "x'",
            "\\g",
            "A",
        ] {
            assert!(check_logins(&[n.into()]).is_err());
        }
        assert!(check_logins(&["x".into(), "x".into()]).is_err());
        assert!(check_logins(&["x".repeat(64)]).is_err());
        assert!(check_logins(&["reader_1".into()]).is_ok());
    }
    #[test]
    fn missing_role_escalation_or_untrusted_grants_are_rejected() {
        let names = ["reader".to_owned()];
        let roles = ["postgres", "supabase_admin", "reader"].map(|role| {
            json!({
                "rolname":role,"rolcanlogin":true,"scram":true,"valid":true,"connect":true,
                "rolsuper":role=="postgres","rolcreatedb":false,"rolcreaterole":false,
                "rolreplication":false,"rolinherit":false,"rolbypassrls":false
            })
        });
        let grant = json!({"parent":"authenticated","child":"reader","admin_option":false,"inherit_option":false,"set_option":true});
        let good = [json!(roles), json!([grant])];
        assert!(validate(&good, &names).is_ok());
        let mut bad = good.clone();
        bad[0].as_array_mut().unwrap().pop();
        assert!(validate(&bad, &names).is_err());
        for key in [
            "rolsuper",
            "rolcreatedb",
            "rolcreaterole",
            "rolreplication",
            "rolinherit",
            "rolbypassrls",
            "scram",
            "valid",
            "connect",
            "rolcanlogin",
        ] {
            let mut bad = good.clone();
            bad[0][2][key] = json!(!good[0][2][key].as_bool().unwrap());
            assert!(validate(&bad, &names).is_err());
        }
        for (key, value) in [
            ("admin_option", json!(true)),
            ("inherit_option", json!(true)),
            ("set_option", json!(false)),
            ("parent", json!("reader")),
            ("child", json!("other")),
        ] {
            let mut bad = good.clone();
            bad[1][0][key] = value;
            assert!(validate(&bad, &names).is_err());
        }
    }
}
