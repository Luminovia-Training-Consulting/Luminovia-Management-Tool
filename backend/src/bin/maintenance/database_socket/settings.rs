//! Read-only PostgreSQL settings and on-disk HBA policy facts.
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use serde_json::Value;
use std::io;

const INVALID: &str = "native database settings or HBA policy check failed";
pub(super) const ROWS: usize = 2;
const MAX_HBA_RULES: usize = 256;

fn current(name: &'static str) -> Expr {
    Func::cust("pg_catalog.current_setting").arg(name).into()
}

use super::json_row;
pub(super) fn queries() -> Vec<SelectStatement> {
    let settings = Query::select()
        .expr_as(Func::cust("pg_catalog.current_database"), "database")
        .expr_as(Expr::custom_keyword("CURRENT_USER"), "user")
        .expr_as(current("server_version_num"), "version")
        .expr_as(current("port"), "port")
        .expr_as(current("unix_socket_group"), "socket_group")
        .expr_as(current("unix_socket_directories"), "socket_directories")
        .expr_as(current("password_encryption"), "password_encryption")
        .expr_as(
            Func::cust("pg_catalog.current_setting")
                .arg("cron.use_background_workers")
                .arg(true),
            "cron_workers",
        )
        .expr_as(
            Expr::from(
                Func::cust("pg_catalog.jsonb_extract_path_text")
                    .arg(
                        Func::cust("pg_catalog.to_jsonb")
                            .arg(Func::cust("pg_catalog.pg_stat_file").arg(current("hba_file"))),
                    )
                    .arg("modification"),
            )
            .cast_as("timestamp with time zone")
            .lte(Func::cust("pg_catalog.pg_postmaster_start_time")),
            "hba_fresh",
        )
        .take();

    let rule_facts = Query::select()
        .expr_as(Expr::col(("r", "type")), "type")
        .expr_as(Expr::col(("r", "database")), "database")
        .expr_as(Expr::col(("r", "user_name")), "user_name")
        .expr_as(Expr::col(("r", "auth_method")), "auth_method")
        .expr_as(
            Expr::col(("r", "file_name")).eq(current("hba_file")),
            "same_file",
        )
        .expr_as(Expr::col(("r", "error")).is_null(), "no_error")
        .from_as(("pg_catalog", "pg_hba_file_rules"), "r")
        .limit((MAX_HBA_RULES + 1) as u64)
        .take();
    let hba = Query::select()
        .expr_as(
            Func::cust("pg_catalog.json_agg").arg(Expr::col("rules")),
            "rules",
        )
        .from_subquery(rule_facts, "rules")
        .take();

    vec![json_row(settings), json_row(hba)]
}

pub(super) fn validate(values: &[Value], expanded: bool) -> io::Result<()> {
    if values.len() != ROWS {
        return Err(io::Error::other(INVALID));
    }
    let settings = &values[0];
    let hba = &values[1];
    if settings.get("database").and_then(Value::as_str) != Some("postgres")
        || settings.get("user").and_then(Value::as_str) != Some("supabase_admin")
        || !settings
            .get("version")
            .and_then(Value::as_str)
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|v| (170000..180000).contains(&v))
        || settings.get("port").and_then(Value::as_str) != Some("5432")
        || settings.get("socket_group").and_then(Value::as_str) != Some("")
        || settings.get("password_encryption").and_then(Value::as_str) != Some("scram-sha-256")
        || settings.get("cron_workers").and_then(Value::as_str) != Some("on")
        || settings.get("hba_fresh").and_then(Value::as_bool) != Some(true)
    {
        return Err(io::Error::other(INVALID));
    }
    if settings.get("socket_directories").and_then(Value::as_str)
        != Some(super::server::socket_directories(expanded).as_str())
    {
        return Err(io::Error::other(INVALID));
    }
    let rules = hba
        .get("rules")
        .and_then(Value::as_array)
        .filter(|rules| !rules.is_empty() && rules.len() <= MAX_HBA_RULES)
        .ok_or_else(|| io::Error::other(INVALID))?;
    let expected_all = serde_json::json!(["all"]);
    let expected_replication = serde_json::json!(["replication"]);
    let mut has_unrestricted_local = false;
    for rule in rules {
        if rule.get("no_error").and_then(Value::as_bool) != Some(true)
            || rule.get("same_file").and_then(Value::as_bool) != Some(true)
        {
            return Err(io::Error::other(INVALID));
        }
        if rule.get("type").and_then(Value::as_str) != Some("local") {
            continue;
        }
        let database_value = rule.get("database");
        let user_name_value = rule.get("user_name");
        let auth_method = rule.get("auth_method").and_then(Value::as_str);
        if database_value == Some(&expected_all)
            && user_name_value == Some(&expected_all)
            && auth_method == Some("scram-sha-256")
        {
            has_unrestricted_local = true;
        }
        let _databases = database_value
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other(INVALID))?;
        let _user_names = user_name_value
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other(INVALID))?;
        let auth_method = auth_method.ok_or_else(|| io::Error::other(INVALID))?;
        if !matches!(auth_method, "scram-sha-256" | "reject") {
            return Err(io::Error::other(INVALID));
        }
        let allowed_reject =
            auth_method == "reject" && database_value == Some(&expected_replication);
        if auth_method == "reject" && !allowed_reject {
            return Err(io::Error::other(INVALID));
        }
    }
    if !has_unrestricted_local {
        return Err(io::Error::other(INVALID));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn query_set_is_fixed_and_reads_reviewed_pg_catalog_facts() {
        let statements = queries();
        assert_eq!(statements.len(), ROWS);
        let settings = statements[0].to_string(PostgresQueryBuilder);
        let hba = statements[1].to_string(PostgresQueryBuilder);
        assert!(settings.contains("server_version_num"));
        assert!(settings.contains("cron.use_background_workers"));
        assert!(settings.contains("CURRENT_USER"));
        assert!(hba.contains("pg_hba_file_rules"));
        assert!(settings.contains("pg_stat_file"));
        assert!(hba.contains("json_agg"));
        assert!(hba.contains("file_name"));
    }

    #[test]
    fn validator_requires_all_facts_and_fixed_result_count() {
        let settings = serde_json::json!({
            "database": "postgres", "user": "supabase_admin", "version": "170000",
            "port": "5432", "socket_group": "",
            "socket_directories": "/var/run/postgresql",
            "password_encryption": "scram-sha-256", "cron_workers": "on",
            "hba_fresh": true
        });
        let hba = serde_json::json!({"rules": [
            {"type":"local", "database":["all"], "user_name":["all"],
             "auth_method":"scram-sha-256", "same_file":true, "no_error":true}
        ]});
        assert!(validate(&[settings.clone(), hba.clone()], false).is_ok());
        assert!(validate(std::slice::from_ref(&settings), false).is_err());
        let mut bad = hba;
        bad["rules"][0]["auth_method"] = Value::String("trust".into());
        assert!(validate(&[settings, bad], false).is_err());
    }
}
