//! Reapply settings only to genuine extension functions. Catalog identity
//! argument text is compared as data and never concatenated into DDL.
mod targets;
use crate::restore_settings::{data, identifier};
use sea_query::{ColumnDef, Expr, ExprTrait, Func, PostgresQueryBuilder, Query, Table};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    io::{self, Read, Write},
};

const LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Deserialize)]
struct Input {
    source: Vec<Source>,
    targets: Vec<CatalogRow>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum CatalogRow {
    Routine(Target),
    Type(Argument),
}
#[derive(Deserialize)]
struct Source {
    schema: String,
    name: String,
    args: String,
    #[serde(deserialize_with = "crate::restore_settings::nullable")]
    configuration: Option<Vec<String>>,
}
#[derive(Deserialize)]
struct Target {
    oid: String,
    schema: String,
    name: String,
    kind: String,
    args: String,
    arg_oids: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Argument {
    oid: String,
    schema: String,
    name: String,
}

fn invalid() -> io::Error {
    io::Error::other("Invalid captured extension setting")
}

pub(crate) fn targets() -> String {
    targets::targets()
}

fn oid(input: &str) -> io::Result<u32> {
    if input.is_empty() || !input.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    input.parse().ok().filter(|n| *n != 0).ok_or_else(invalid)
}

fn signature(target: &Target, names: &BTreeMap<u32, String>) -> io::Result<String> {
    let ids = target
        .arg_oids
        .split_whitespace()
        .map(oid)
        .collect::<io::Result<Vec<_>>>()?;
    let arguments = ids
        .iter()
        .map(|id| names.get(id).map(String::as_str).ok_or_else(invalid))
        .collect::<io::Result<Vec<_>>>()?;
    Ok(format!(
        "{}.{}({})",
        identifier(&target.schema)?,
        identifier(&target.name)?,
        arguments.join(",")
    ))
}

fn set(name: &str, value: Expr) -> Expr {
    Func::cust("pg_catalog.set_config")
        .arg(data(name))
        .arg(value)
        .arg(true)
        .into()
}

fn current(name: &str) -> Expr {
    Func::cust("pg_catalog.current_setting")
        .arg(data(name))
        .arg(true)
        .into()
}

fn emit(output: &mut String, query: &sea_query::SelectStatement) {
    output.push_str(&query.to_string(PostgresQueryBuilder));
    output.push_str(";\n");
}

fn verify_target(output: &mut String, target_oid: u32, signature: &str) {
    let dependency = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_depend"), "d")
        .and_where(
            Expr::col(("d", "classid")).eq(Expr::val("pg_catalog.pg_proc").cast_as("regclass")),
        )
        .and_where(
            Expr::col(("d", "refclassid"))
                .eq(Expr::val("pg_catalog.pg_extension").cast_as("regclass")),
        )
        .and_where(Expr::col(("d", "objid")).eq(Expr::val(target_oid).cast_as("oid")))
        .and_where(Expr::col(("d", "deptype")).eq("e"))
        .take();
    let same = Expr::from(Func::cust("pg_catalog.to_regprocedure").arg(data(signature)))
        .cast_as("oid")
        .eq(Expr::val(target_oid).cast_as("oid"))
        .and(Expr::exists(dependency));
    // A NOT NULL CHECK constraint rejects a dropped or rebound target,
    // including the NULL returned for a missing signature.
    let guard = Query::update()
        .table(("pg_temp", "restore_member"))
        .value("confirmed", same)
        .to_string(PostgresQueryBuilder);
    writeln!(output, "{guard};").unwrap();
}

fn setting(option: &str) -> io::Result<(&str, &str)> {
    let (key, value) = option.split_once('=').ok_or_else(invalid)?;
    if key.is_empty()
        || key.len() > 63
        || !key.split('.').all(|part| {
            let mut bytes = part.bytes();
            bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        || value.contains('\0')
        // Changing the client parser's encoding can reinterpret later
        // identifiers, even when they were correctly quoted in UTF-8.
        || key.eq_ignore_ascii_case("client_encoding")
    {
        return Err(invalid());
    }
    Ok((key, value))
}

fn render_plan(input: &Input) -> io::Result<String> {
    let mut by_identity = BTreeMap::new();
    let mut names = BTreeMap::new();
    for row in &input.targets {
        let target = match row {
            CatalogRow::Type(arg) => {
                let name = format!("{}.{}", identifier(&arg.schema)?, identifier(&arg.name)?);
                if names.insert(oid(&arg.oid)?, name).is_some() {
                    return Err(invalid());
                }
                continue;
            }
            CatalogRow::Routine(target) => target,
        };
        if by_identity
            .insert((&target.schema, &target.name, &target.args), target)
            .is_some()
        {
            return Err(invalid());
        }
    }
    let mut output = String::from("BEGIN;\n");
    let table = Table::create()
        .temporary()
        .table("restore_member")
        .col(
            ColumnDef::new("confirmed")
                .boolean()
                .not_null()
                .check(Expr::col("confirmed")),
        )
        .col(ColumnDef::new("value").text())
        .to_string(PostgresQueryBuilder);
    let initial = Query::insert()
        .into_table(("pg_temp", "restore_member"))
        .columns(["confirmed"])
        .values_panic([Expr::val(true)])
        .to_string(PostgresQueryBuilder);
    writeln!(output, "{table} ON COMMIT DROP;\n{initial};").unwrap();
    for item in &input.source {
        let Some(target) = by_identity.get(&(&item.schema, &item.name, &item.args)) else {
            // As in the original restore, leave ordinary functions untouched.
            continue;
        };
        // The preceding restore also used ALTER FUNCTION, which cannot
        // change a procedure or aggregate.
        if !matches!(target.kind.as_str(), "f" | "w") {
            if item.configuration.is_none() {
                continue;
            }
            return Err(invalid());
        }
        let signature = signature(target, &names)?;
        verify_target(&mut output, oid(&target.oid)?, &signature);
        // SeaQuery has no ALTER FUNCTION settings builder. Only quoted
        // individual identifiers and a fixed grammar reach these lines.
        writeln!(output, "ALTER FUNCTION {signature} RESET ALL;").unwrap();
        for option in item.configuration.as_deref().unwrap_or_default() {
            let (key, value) = setting(option)?;
            // Preserve session settings via a temp row. SET FROM CURRENT
            // keeps GUC normalization and list parsing (e.g. search_path).
            let prior = Query::update()
                .table(("pg_temp", "restore_member"))
                .value("value", current(key))
                .to_string(PostgresQueryBuilder);
            let previous = Expr::SubQuery(
                None,
                Box::new(
                    Query::select()
                        .column("value")
                        .from(("pg_temp", "restore_member"))
                        .take()
                        .into(),
                ),
            );
            writeln!(output, "{prior};").unwrap();
            emit(
                &mut output,
                Query::select().expr(set(key, data(value)).is_not_null()),
            );
            writeln!(
                output,
                "ALTER FUNCTION {signature} SET {} FROM CURRENT;",
                identifier(key)?
            )
            .unwrap();
            emit(
                &mut output,
                Query::select().expr(set(key, previous).is_not_null()),
            );
            if output.len() as u64 > LIMIT {
                return Err(invalid());
            }
        }
        if output.len() as u64 > LIMIT {
            return Err(invalid());
        }
    }
    output.push_str("COMMIT;\n");
    Ok(output)
}

pub(crate) fn plan() -> io::Result<()> {
    let mut data = Vec::new();
    io::stdin().lock().take(LIMIT + 1).read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err(invalid());
    }
    let input: Input = serde_json::from_slice(&data).map_err(|_| invalid())?;
    io::stdout()
        .lock()
        .write_all(render_plan(&input)?.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_extension_targets_are_altered_and_catalogue_text_stays_data() {
        let input: Input = serde_json::from_value(json!({
            "source": [
                {"schema":"ext","name":"f","args":"ignored SQL text", "configuration":["search_path=public, pg_catalog","work_mem=8MB"]},
                {"schema":"public","name":"ordinary","args":"","configuration":["bad"]},
            ],
            "targets": [
                {"schema":"ext","name":"f","args":"ignored SQL text","kind":"f","oid":"4242","arg_oids":"23 23"},
                    {"oid":"23","schema":"pg_catalog","name":"int4"}
            ]
        })).unwrap();
        let sql = render_plan(&input).unwrap();
        assert!(sql.starts_with("BEGIN;\n"));
        assert!(sql.ends_with("COMMIT;\n"));
        assert!(sql.contains(
            r#"ALTER FUNCTION "ext"."f"("pg_catalog"."int4","pg_catalog"."int4") RESET ALL;"#
        ));
        assert!(sql.contains(r#"SET "search_path" FROM CURRENT;"#));
        assert!(
            !sql.contains("ordinary")
                && !sql.contains("ignored SQL text")
                && !sql.contains("public, pg_catalog")
        );
        assert_eq!(sql.matches("pg_catalog.set_config(").count(), 4);
    }

    #[test]
    fn setting_values_are_data_and_identifiers_cannot_escape() {
        assert!(identifier("function\n\\quit").is_err());
        assert_eq!(identifier("a\"b").unwrap(), "\"a\"\"b\"");
        assert!(setting("bad'; drop table test=x").is_err());
        assert!(setting("client_encoding=LATIN1").is_err());
        let sql = Query::select()
            .expr(data("';\n\\quit"))
            .to_string(PostgresQueryBuilder);
        assert!(sql.contains("273b0a5c71756974"));
        assert!(!sql.contains("\\quit"));
    }
}
