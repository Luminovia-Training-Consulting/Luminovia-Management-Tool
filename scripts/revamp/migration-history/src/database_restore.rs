//! Only the owned, isolated complete-restore operator consumes this plan.
//! SeaQuery covers all reads and catalog writes. PostgreSQL utility grammar
//! (CREATE/ALTER/COMMENT) has no SeaQuery equivalent and accepts no binds.
use crate::restore_settings::{data, identifier};
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use serde::Deserialize;
#[cfg(test)]
use serde_json::{Value, json};
use std::{collections::BTreeSet, fmt::Write as _, io};

const MAX: u64 = 4 << 20;
#[derive(Deserialize)]
pub(crate) struct Database {
    pub(crate) name: String,
    pub(crate) part: String,
    pub(crate) summary: serde_json::Value,
    owner: String,
    encoding: String,
    #[serde(rename = "localeProvider")]
    provider: String,
    locale: Option<String>,
    collate: String,
    ctype: String,
}
#[derive(Deserialize)]
struct Settings {
    connection_limit: i32,
    #[serde(deserialize_with = "crate::restore_settings::nullable")]
    acl: Option<String>,
    template: bool,
    #[serde(deserialize_with = "crate::restore_settings::nullable")]
    comment: Option<String>,
    settings: Vec<Overrides>,
}
#[derive(Deserialize)]
struct Overrides {
    #[serde(deserialize_with = "crate::restore_settings::nullable")]
    role: Option<String>,
    values: Vec<String>,
}

fn invalid() -> io::Error {
    io::Error::other("invalid isolated database restore settings")
}

// A quoted PostgreSQL escape literal with only hex byte escapes. In particular
// psql cannot interpret text from comments or options as a meta-command.
fn literal(text: &str) -> io::Result<String> {
    if text.contains('\0') {
        return Err(invalid());
    }
    let mut out = String::from("E'");
    for byte in text.as_bytes() {
        write!(out, "\\x{byte:02x}").unwrap();
    }
    out.push('\'');
    Ok(out)
}

pub(crate) fn databases() -> String {
    let names = Query::select()
        .column("datname")
        .from(("pg_catalog", "pg_database"))
        .take();
    let mut sql = Query::select()
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("db")))
        .from_subquery(names, "db")
        .to_string(PostgresQueryBuilder);
    sql.push_str(";\n");
    sql
}

pub(crate) fn database_name(name: &str) -> io::Result<String> {
    // libpq interprets connection strings specially when passed to --dbname.
    if name.contains('=') || name.starts_with("postgresql://") || name.starts_with("postgres://") {
        return Err(invalid());
    }
    identifier(name)
}

pub(crate) struct Plan {
    pub(crate) prepare: String,
    pub(crate) finish: String,
}
fn restore(db: &Database, existing: bool) -> io::Result<Plan> {
    let settings =
        Settings::deserialize(&db.summary["database_settings"]).map_err(|_| invalid())?;
    if settings.connection_limit < -1 || db.encoding != "UTF8" {
        return Err(invalid());
    }
    let name = database_name(&db.name)?;
    let owner = identifier(&db.owner)?;
    let mut prepare = String::new();
    if !existing {
        let locale = match db.provider.as_str() {
            "i" => format!(
                "LOCALE_PROVIDER icu ICU_LOCALE {}",
                literal(db.locale.as_deref().ok_or_else(invalid)?)?
            ),
            "c" => format!(
                "LOCALE_PROVIDER libc LC_COLLATE {} LC_CTYPE {}",
                literal(&db.collate)?,
                literal(&db.ctype)?
            ),
            "b" => format!(
                "LOCALE_PROVIDER builtin BUILTIN_LOCALE {}",
                literal(db.locale.as_deref().ok_or_else(invalid)?)?
            ),
            _ => return Err(invalid()),
        };
        writeln!(
            prepare,
            "CREATE DATABASE {name} TEMPLATE template0 ENCODING 'UTF8' {locale} OWNER {owner};"
        )
        .unwrap();
    }
    writeln!(
        prepare,
        "ALTER DATABASE {name} OWNER TO {owner};\nALTER DATABASE {name} CONNECTION LIMIT {};",
        settings.connection_limit
    )
    .unwrap();
    let acl = match &settings.acl {
        Some(value) if !value.contains('\0') => data(value).cast_as("_aclitem"),
        Some(_) => return Err(invalid()),
        None => Expr::val(Option::<String>::None),
    };
    let update = Query::update()
        .table(("pg_catalog", "pg_database"))
        .value("datacl", acl)
        .value("datistemplate", settings.template)
        .and_where(Expr::col("datname").eq(data(&db.name)))
        .to_string(PostgresQueryBuilder);
    let comment = settings
        .comment
        .as_deref()
        .map(literal)
        .transpose()?
        .unwrap_or_else(|| "NULL".to_owned());
    let mut finish = format!(
        "BEGIN;\n{update};\nCOMMENT ON DATABASE {name} IS {comment};\nALTER DATABASE {name} RESET ALL;\n"
    );
    let mut roles = BTreeSet::new();
    for entry in &settings.settings {
        if !roles.insert(&entry.role) {
            return Err(invalid());
        }
        let prefix = match &entry.role {
            None => format!("ALTER DATABASE {name}"),
            Some(role) => {
                let prefix = format!("ALTER ROLE {} IN DATABASE {name}", identifier(role)?);
                writeln!(finish, "{prefix} RESET ALL;").unwrap();
                prefix
            }
        };
        for option in &entry.values {
            let (key, value) = option.split_once('=').ok_or_else(invalid)?;
            if key.len() > 63
                || !key.split('.').all(|part| {
                    let mut bytes = part.bytes();
                    bytes
                        .next()
                        .is_some_and(|b| b == b'_' || b.is_ascii_alphabetic())
                        && bytes.all(|b| b == b'_' || b.is_ascii_alphanumeric())
                })
            {
                return Err(invalid());
            }
            let key = key
                .split('.')
                .map(identifier)
                .collect::<io::Result<Vec<_>>>()?
                .join(".");
            writeln!(finish, "{prefix} SET {key} TO {};", literal(value)?).unwrap();
            if finish.len() > MAX as usize {
                return Err(invalid());
            }
        }
    }
    finish.push_str("COMMIT;\n");
    Ok(Plan { prepare, finish })
}

pub(crate) fn plans(existing: &str, sources: &[Database]) -> io::Result<Vec<Plan>> {
    #[derive(Deserialize)]
    struct Row {
        datname: String,
    }
    let existing = existing
        .lines()
        .map(|line| {
            serde_json::from_str::<Row>(line)
                .map(|row| row.datname)
                .map_err(|_| invalid())
        })
        .collect::<io::Result<BTreeSet<_>>>()?;
    let mut size = 0;
    let mut seen = BTreeSet::new();
    if sources.is_empty() || sources.len() > 1000 || !existing.contains("postgres") {
        return Err(invalid());
    }
    sources
        .iter()
        .map(|db| {
            if db.summary["database"] != db.name || !seen.insert(&db.name) {
                return Err(invalid());
            }
            let plan = restore(db, existing.contains(&db.name))?;
            size += plan.prepare.len() + plan.finish.len();
            if size > MAX as usize {
                return Err(invalid());
            }
            Ok(plan)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        json!({
            "name":"database \"one\"", "owner":"admin", "encoding":"UTF8",
            "localeProvider":"c","collate":"C","ctype":"C",
            "part":"database-000.dump.age","summary":{"database":"database \"one\"","database_settings":{"connection_limit":22,"template":false,"acl":null,
                "comment":"quoted value\\\n\\quit", "settings":[{"role":null,"values":["app.mode=foo=bar"]}]}}
        })
    }

    #[test]
    fn preflight_rejects_duplicate_and_misbound_databases() {
        let existing = r#"{"datname":"postgres"}"#;
        let mut sources: Vec<Database> =
            serde_json::from_value(json!([sample(), sample()])).unwrap();
        assert!(plans(existing, &sources).is_err());
        sources.pop();
        assert_eq!(plans(existing, &sources).unwrap().len(), 1);
        sources[0].summary["database"] = json!("unrelated");
        assert!(plans(existing, &sources).is_err());
    }

    #[test]
    fn settings_are_encoded_and_existing_databases_are_preserved() {
        let db = serde_json::from_value(sample()).unwrap();
        let script = restore(&db, true).unwrap();
        assert!(!script.prepare.contains("CREATE DATABASE"));
        assert!(
            restore(&db, false)
                .unwrap()
                .prepare
                .contains("CREATE DATABASE")
        );
        let finish = script.finish;
        assert!(finish.starts_with("BEGIN;") && finish.ends_with("COMMIT;\n"));
        assert!(!finish.contains("foo=bar") && !finish.contains("\\quit"));
    }

    #[test]
    fn never_convert_missing_role_to_global_or_name_to_connection_options() {
        let mut row = sample();
        row["summary"]["database_settings"]["settings"][0]
            .as_object_mut()
            .unwrap()
            .remove("role");
        assert!(restore(&serde_json::from_value(row).unwrap(), false).is_err());
        for name in [
            "host=localhost",
            "postgresql://external",
            "postgres://remote",
            "bad\nname",
            "",
        ] {
            let mut row = sample();
            row["name"] = json!(name);
            assert!(restore(&serde_json::from_value(row).unwrap(), false).is_err());
        }
    }
}
