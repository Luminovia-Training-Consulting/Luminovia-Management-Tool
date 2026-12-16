//! Input-free upgrade probes. The controller pins both statements together.
//! Compare provider versions here, leaving PostgreSQL to read its own catalog.
use sea_query::{Expr, Func, Order, PostgresQueryBuilder, Query};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    io::{self, Read, Write},
};

const BAD: &str = "invalid database inventory";
const LIMIT: usize = 4096;
const MAX_INPUT: u64 = 2 * 1024 * 1024;

fn probes() -> String {
    let size = Query::select()
        .expr(
            Func::cust("pg_catalog.pg_database_size")
                .arg(Func::cust("pg_catalog.current_database")),
        )
        .to_string(PostgresQueryBuilder);
    // One JSON value per line preserves NULL and embedded delimiters.
    let record = Func::cust("pg_catalog.json_build_array")
        .args(["datname", "datallowconn", "datistemplate", "datcollversion"].map(Expr::col))
        .arg(Func::cust("pg_catalog.pg_database_collation_actual_version").arg(Expr::col("oid")));
    let inventory = Query::select()
        .expr(record)
        .from(("pg_catalog", "pg_database"))
        .order_by("oid", Order::Asc)
        .limit(LIMIT as u64 + 1)
        .to_string(PostgresQueryBuilder);
    format!("{size};\n{inventory};\n")
}

pub(crate) fn emit() -> Result<(), &'static str> {
    io::stdout()
        .lock()
        .write_all(probes().as_bytes())
        .map_err(|_| BAD)
}

#[derive(Deserialize)]
struct Database(String, bool, bool, Option<String>, Option<String>);

fn mismatches(input: &str) -> Result<Vec<String>, &'static str> {
    let mut seen = BTreeSet::new();
    let mut changed = Vec::new();
    for line in input.lines() {
        let Database(name, allowed, _template, stored, actual) =
            serde_json::from_str(line).map_err(|_| BAD)?;
        if name.is_empty()
            || name.len() > 63
            || name.contains('\0')
            || seen.len() >= LIMIT
            || !seen.insert(name.clone())
        {
            return Err(BAD);
        }
        if stored.is_some() && stored != actual {
            // psql interprets URI/conninfo database arguments as connection options.
            // Restrict automated maintenance to ordinary database identifiers.
            if !allowed
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            {
                return Err(BAD);
            }
            changed.push(name);
        }
    }
    if !seen.contains("postgres") {
        return Err(BAD);
    }
    Ok(changed)
}

pub(crate) fn check() -> Result<(), &'static str> {
    let mut input = String::new();
    io::stdin()
        .take(MAX_INPUT + 1)
        .read_to_string(&mut input)
        .map_err(|_| BAD)?;
    if input.len() as u64 > MAX_INPUT {
        return Err(BAD);
    }
    serde_json::to_writer(io::stdout().lock(), &mismatches(&input)?).map_err(|_| BAD)
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "[\"postgres\",true,false,\"2.41\",\"2.41\"]\n";
    #[test]
    fn controller_pins_both_probes() {
        use sha2::{Digest, Sha256};
        assert_eq!(
            format!("{:x}", Sha256::digest(probes())),
            "c51a919c05470702089d193dbbe8c450810d1f6002eea536d0faf88abc4a055d"
        );
    }

    #[test]
    fn compares_null_and_changed_versions() {
        let records = format!(
            "{BASE}{}\n{}\n{}",
            r#"["template0",false,true,null,"2.41"]"#,
            r#"["academy",true,false,"2.40",null]"#,
            r#"["cms",true,false,"2.40","2.41"]"#
        );
        assert_eq!(mismatches(&records).unwrap(), ["academy", "cms"]);
        assert!(mismatches(BASE).unwrap().is_empty());
    }
    #[test]
    fn rejects_incomplete_duplicate_or_unsafe_inventory() {
        assert!(mismatches("").is_err());
        for record in [
            BASE,
            "[]",
            r#"["cms",false,false,"a","b"]"#,
            r#"["host=elsewhere",true,false,"a","b"]"#,
            r#"["postgres://remote",true,false,"a","b"]"#,
        ] {
            assert!(mismatches(&format!("{BASE}{record}")).is_err());
        }
        let extra = (0..LIMIT)
            .map(|i| format!("[\"db{i}\",true,false,null,null]\n"))
            .collect::<String>();
        assert!(mismatches(&format!("{BASE}{extra}")).is_err());
    }
}
