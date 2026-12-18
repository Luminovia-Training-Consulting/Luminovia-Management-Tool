//! Generates `docs/API_REFERENCE.md` from replayed PostgreSQL migrations.
//! Ported from `scripts/generate-api-reference.mjs`.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use serde::Deserialize;
use serde_json::Value;

use super::ops_db::{migration_source_inventory, repo_root, with_disposable_database};

#[derive(Debug, Deserialize)]
struct ProcRow {
    name: String,
    args: String,
    result: String,
    authenticated: bool,
    anon: bool,
    service: bool,
    definer: bool,
}

#[derive(Debug, Deserialize)]
struct RestRow {
    name: String,
    kind: String,
    rls: bool,
    select: bool,
    insert: bool,
    update: bool,
    delete: bool,
    columns: Vec<String>,
}

struct AccountRoute {
    method: String,
    path: String,
    purpose: String,
}

fn escape_cell(value: &str) -> String {
    value.replace('|', "\\|").replace('\n', " ")
}

fn account_operations() -> Result<Vec<AccountRoute>, String> {
    let raw = include_str!("../../contracts/accounts.json");
    let doc: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let paths = doc
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| "accounts.json missing paths object".to_owned())?;
    let mut routes = Vec::new();
    for (path, methods) in paths {
        let Some(map) = methods.as_object() else {
            continue;
        };
        for (method, op) in map {
            let trimmed = path.strip_prefix("/v1").unwrap_or(path);
            let rel = if trimmed.is_empty() { "/" } else { trimmed };
            routes.push(AccountRoute {
                method: method.to_ascii_uppercase(),
                path: rel.to_owned(),
                purpose: op
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            });
        }
    }
    Ok(routes)
}

fn format_grant(row: &ProcRow) -> String {
    let mut roles = Vec::new();
    if row.authenticated {
        roles.push("authenticated");
    }
    if row.anon {
        roles.push("anon");
    }
    if row.service {
        roles.push("service_role");
    }
    if roles.is_empty() {
        "No listed API role".to_owned()
    } else {
        roles.join(", ")
    }
}

fn format_rest_methods(row: &RestRow) -> String {
    let mut m = Vec::new();
    if row.select {
        m.push("GET");
    }
    if row.insert {
        m.push("POST");
    }
    if row.update {
        m.push("PATCH");
    }
    if row.delete {
        m.push("DELETE");
    }
    m.join(", ")
}

fn split_md_row(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
        return None;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            cur.push(ch);
            escaped = true;
        } else if ch == '|' {
            cells.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_owned());
    Some(cells)
}

pub fn align_markdown_tables(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        if let Some(header) = split_md_row(lines[i])
            && i + 1 < lines.len()
            && let Some(sep) = split_md_row(lines[i + 1])
            && sep.len() == header.len()
            && sep
                .iter()
                .all(|c| !c.is_empty() && c.bytes().all(|b| b == b'-'))
        {
            let mut rows = vec![header];
            let mut j = i + 2;
            while j < lines.len() {
                if let Some(r) = split_md_row(lines[j])
                    && r.len() == rows[0].len()
                {
                    rows.push(r);
                    j += 1;
                } else {
                    break;
                }
            }
            let cols = rows[0].len();
            let mut widths = vec![3usize; cols];
            for row in &rows {
                for (c, cell) in row.iter().enumerate() {
                    widths[c] = widths[c].max(cell.chars().count());
                }
            }
            let render_row = |cells: &[String]| {
                let padded: Vec<String> = cells
                    .iter()
                    .enumerate()
                    .map(|(c, cell)| {
                        let len = cell.chars().count();
                        let pad = widths[c].saturating_sub(len);
                        format!("{cell}{}", " ".repeat(pad))
                    })
                    .collect();
                format!("| {} |", padded.join(" | "))
            };
            out.push(render_row(&rows[0]));
            let seps: Vec<String> = widths.iter().map(|&w| "-".repeat(w)).collect();
            out.push(format!("| {} |", seps.join(" | ")));
            for row in &rows[1..] {
                out.push(render_row(row));
            }
            i = j;
            continue;
        }
        out.push(lines[i].to_owned());
        i += 1;
    }
    let mut joined = out.join("\n");
    joined.push('\n');
    joined
}

fn render_reference(
    count: usize,
    latest_version: &str,
    fingerprint: &str,
    account_routes: &[AccountRoute],
    rest_rows: &[RestRow],
    proc_rows: &[ProcRow],
) -> String {
    let account_table = account_routes
        .iter()
        .map(|r| {
            format!(
                "| {} | {} | {} |",
                escape_cell(&r.method),
                escape_cell(&r.path),
                escape_cell(&r.purpose)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let rest_table = rest_rows
        .iter()
        .map(|r| {
            let rls = if r.kind == "view" {
                "view definition"
            } else if r.rls {
                "enabled"
            } else {
                "disabled"
            };
            format!(
                "| {} | {} | {} | {} | {} |",
                escape_cell(&r.name),
                r.kind,
                format_rest_methods(r),
                rls,
                escape_cell(&r.columns.join(", "))
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let proc_table = proc_rows
        .iter()
        .map(|r| {
            let args = if r.args.is_empty() { "none" } else { &r.args };
            let sec = if r.definer { "DEFINER" } else { "INVOKER" };
            format!(
                "| {} | {} | {} | {} | {} |",
                escape_cell(&r.name),
                escape_cell(args),
                escape_cell(&r.result),
                format_grant(r),
                sec
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let template = include_str!("api_reference_template.md");
    let raw = template
        .replace("{{COUNT}}", &count.to_string())
        .replace("{{LATEST_VERSION}}", latest_version)
        .replace("{{PROC_COUNT}}", &proc_rows.len().to_string())
        .replace("{{REST_COUNT}}", &rest_rows.len().to_string())
        .replace("{{FINGERPRINT}}", fingerprint)
        .replace("{{ACCOUNT_TABLE}}", &account_table)
        .replace("{{REST_TABLE}}", &rest_table)
        .replace("{{PROC_TABLE}}", &proc_table);
    align_markdown_tables(&raw)
}

pub async fn generate_api_reference(root: &Path) -> Result<usize, String> {
    let (count, latest_version, fingerprint) = migration_source_inventory(root)?;
    let account_routes = account_operations()?;

    let (proc_rows, rest_rows) = with_disposable_database("api_reference", |db| async move {
        let proc_val = db
            .sql_json(
                "select coalesce(jsonb_agg(jsonb_build_object(
                   'name', p.proname,
                   'args', pg_get_function_arguments(p.oid),
                   'result', pg_get_function_result(p.oid),
                   'authenticated', has_function_privilege('authenticated', p.oid, 'EXECUTE'),
                   'anon', has_function_privilege('anon', p.oid, 'EXECUTE'),
                   'service', has_function_privilege('service_role', p.oid, 'EXECUTE'),
                   'definer', p.prosecdef
                 ) order by p.proname, pg_get_function_identity_arguments(p.oid)), '[]'::jsonb)
                 from pg_proc p join pg_namespace n on n.oid = p.pronamespace
                 where n.nspname = 'public' and p.prokind = 'f'
                   and not exists(select 1 from pg_depend d where d.classid = 'pg_proc'::regclass and d.objid = p.oid and d.deptype = 'e')",
            )
            .await?;
        let rest_val = db
            .sql_json(
                "select coalesce(jsonb_agg(jsonb_build_object(
                   'name', c.relname,
                   'kind', case when c.relkind in ('v','m') then 'view' else 'table' end,
                   'rls', c.relrowsecurity,
                   'select', has_table_privilege('authenticated',c.oid,'SELECT') or has_any_column_privilege('authenticated',c.oid,'SELECT'),
                   'insert', has_table_privilege('authenticated',c.oid,'INSERT') or has_any_column_privilege('authenticated',c.oid,'INSERT'),
                   'update', has_table_privilege('authenticated',c.oid,'UPDATE') or has_any_column_privilege('authenticated',c.oid,'UPDATE'),
                   'delete', has_table_privilege('authenticated',c.oid,'DELETE'),
                   'columns', (select coalesce(jsonb_agg(a.attname order by a.attnum),'[]'::jsonb)
                     from pg_attribute a where a.attrelid=c.oid and a.attnum>0 and not a.attisdropped
                     and (has_column_privilege('authenticated',c.oid,a.attname,'SELECT')
                       or has_column_privilege('authenticated',c.oid,a.attname,'INSERT')
                       or has_column_privilege('authenticated',c.oid,a.attname,'UPDATE')))
                 ) order by c.relname),'[]'::jsonb)
                 from pg_class c join pg_namespace n on n.oid=c.relnamespace
                 where n.nspname='public' and c.relkind in ('r','p','v','m')
                   and not exists(select 1 from pg_depend d where d.classid='pg_class'::regclass and d.objid=c.oid and d.deptype='e')
                   and (has_table_privilege('authenticated',c.oid,'SELECT,INSERT,UPDATE,DELETE')
                     or has_any_column_privilege('authenticated',c.oid,'SELECT,INSERT,UPDATE'))",
            )
            .await?;
        let procs: Vec<ProcRow> =
            serde_json::from_value(proc_val).map_err(|e| e.to_string())?;
        let rests: Vec<RestRow> =
            serde_json::from_value(rest_val).map_err(|e| e.to_string())?;
        Ok((procs, rests))
    })
    .await?;

    let rendered = render_reference(
        count,
        &latest_version,
        &fingerprint,
        &account_routes,
        &rest_rows,
        &proc_rows,
    );
    fs::write(root.join("docs/API_REFERENCE.md"), rendered).map_err(|e| e.to_string())?;
    Ok(proc_rows.len())
}

pub async fn run_generate_api_reference(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("Usage: luminovia-ops --generate-api-reference");
        return ExitCode::FAILURE;
    }
    match generate_api_reference(&repo_root()).await {
        Ok(count) => {
            println!(
                "Generated authenticated API reference from {count} migrated public functions; no user data or credentials included."
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_operations_and_table_alignment_work() {
        let ops = account_operations().unwrap();
        assert!(!ops.is_empty());
        let aligned = align_markdown_tables("| A | Longer |\n| --- | --- |\n| 1 | 2 |\n");
        assert_eq!(
            aligned,
            "| A   | Longer |\n| --- | ------ |\n| 1   | 2      |\n"
        );
    }
}
