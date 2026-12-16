//! Read a single isolated psql stream. Only row markers leave counted tables.
//! No record data, migration text or role details are echoed on errors.
use migration_history::History;
use sea_query::{Expr, Func, Order, PostgresQueryBuilder, Query};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read},
    path::Path,
};

const TABLES: [(&str, &str, &str); 13] = [
    ("auth_users", "auth", "users"),
    ("profiles", "public", "profiles"),
    ("jobs", "public", "jobs"),
    ("job_claims", "public", "job_claims"),
    ("assignment_sessions", "public", "assignment_sessions"),
    ("personal_events", "public", "personal_events"),
    ("documents", "public", "documents"),
    ("document_versions", "public", "document_versions"),
    ("messages", "public", "messages"),
    ("contracts", "public", "contracts"),
    ("invoices", "public", "invoices"),
    ("notifications", "public", "notifications"),
    ("storage_objects", "storage", "objects"),
];

pub(crate) fn render(upgrade: bool) -> String {
    let mut sql = crate::restore_dao::render();
    let marker = |name: &'static str| {
        Query::select()
            .expr(Expr::val(name))
            .to_string(PostgresQueryBuilder)
    };
    for (key, schema, table) in TABLES {
        sql.push_str(&marker(key));
        sql.push_str(";\n");
        sql.push_str(
            &Query::select()
                .expr(Expr::val(1))
                .from((schema, table))
                .to_string(PostgresQueryBuilder),
        );
        sql.push_str(";\n");
    }
    if upgrade {
        sql.push_str(&marker("journal"));
        sql.push_str(";\n");
        let records = Query::select()
            .columns(["version", "statements"])
            .from(("supabase_migrations", "schema_migrations"))
            .order_by("version", Order::Asc)
            .take();
        sql.push_str(
            &Query::select()
                .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("record")))
                .from_subquery(records, "record")
                .to_string(PostgresQueryBuilder),
        );
        sql.push_str(";\n");
    }
    sql.push_str(&marker("done"));
    sql.push_str(";\n");
    sql
}

fn invalid() -> io::Error {
    io::Error::other("invalid isolated restore evidence")
}

fn line(reader: &mut impl BufRead, bytes: &mut Vec<u8>, limit: u64) -> io::Result<()> {
    bytes.clear();
    reader.take(limit).read_until(b'\n', bytes)?;
    if bytes.pop() != Some(b'\n') {
        return Err(invalid());
    }
    Ok(())
}

pub(crate) fn summarize(mut reader: impl BufRead, checkout: Option<&Path>) -> io::Result<Value> {
    let mut buf = Vec::new();
    let mut rls = BTreeMap::new();
    let mut limits = Value::Null;
    let mut versions = Vec::new();
    let mut metadata = None;
    for _ in 0..65536 {
        line(&mut reader, &mut buf, 16384)?;
        if buf == TABLES[0].0.as_bytes() {
            break;
        }
        let row: Value = serde_json::from_slice(&buf).map_err(|_| invalid())?;
        if row.get("server_version").is_some() && metadata.is_none() {
            metadata = Some(row);
        } else if let Some(name) = row["relname"].as_str() {
            let enabled = row["relrowsecurity"].as_bool().ok_or_else(invalid)?;
            if rls.insert(name.to_owned(), enabled).is_some() {
                return Err(invalid());
            }
        } else if row.get("total_quota_bytes").is_some() && limits.is_null() {
            limits = row;
        } else if let Some(version) = row["version"].as_str() {
            if version.len() != 14
                || !version.bytes().all(|v| v.is_ascii_digit())
                || versions.len() >= 4096
                || versions
                    .last()
                    .is_some_and(|last: &String| last.as_str() >= version)
            {
                return Err(invalid());
            }
            versions.push(version.to_owned());
        } else {
            return Err(invalid());
        }
    }
    let meta = metadata.ok_or_else(invalid)?;
    let mut counts = BTreeMap::new();
    for (key, _, _) in TABLES {
        if buf != key.as_bytes() {
            return Err(invalid());
        }
        let mut count = 0u64;
        loop {
            line(&mut reader, &mut buf, 128)?;
            if buf != b"1" {
                break;
            }
            count = count.checked_add(1).ok_or_else(invalid)?;
        }
        counts.insert(key, count);
    }
    if let Some(root) = checkout {
        if buf != b"journal" || versions.is_empty() {
            return Err(invalid());
        }
        let history = History::from_checkout(root)?;
        let sources: BTreeMap<_, _> = history
            .academy_sources()
            .map(|(name, text)| (&name[..14], text))
            .collect();
        for version in &versions {
            let source = sources.get(version.as_str()).ok_or_else(invalid)?;
            line(&mut reader, &mut buf, (source.len() as u64) * 6 + 1024)?;
            let record: Value = serde_json::from_slice(&buf).map_err(|_| invalid())?;
            let statements = record["statements"].as_array().ok_or_else(invalid)?;
            if record["version"] != *version
                || statements.len() != 1
                || statements[0].as_str() != Some(*source)
            {
                return Err(invalid());
            }
        }
        line(&mut reader, &mut buf, 128)?;
    }
    if buf != b"done" || !reader.fill_buf()?.is_empty() {
        return Err(invalid());
    }
    let denied = |key: &str| meta[key].as_bool().map(|x| !x).ok_or_else(invalid);
    Ok(json!({
        "collation":{"provider":meta["provider"],"locale":meta["locale"],"storedVersion":meta["storedVersion"],"actualVersion":meta["actualVersion"]},
        "summary":{
            "server_version":meta["server_version"].as_str().ok_or_else(invalid)?,
            "bootstrap_role":meta["bootstrap_role"].as_str().ok_or_else(invalid)?,
            "counts":counts,"rls":rls,"limits":limits,"migrations":versions,
            "protection":{
                "authenticated_cannot_change_limits":denied("authenticated_update_limits")?,
                "anon_cannot_read_limits":denied("anon_read_limits")?,
                "authenticated_cannot_update_documents":denied("authenticated_update_documents")?
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> String {
        let metadata = json!({
            "server_version":"17.12", "bootstrap_role":"supabase_admin",
            "provider":"i","locale":"en-US","storedVersion":"1","actualVersion":"1",
            "authenticated_update_limits":false,"anon_read_limits":true,"authenticated_update_documents":false
        });
        let mut data = format!("{metadata}\n");
        data.push_str("{\"relname\":\"jobs\",\"relrowsecurity\":true}\n");
        data.push_str("{\"version\":\"20261111000000\"}\n");
        for (key, _, _) in TABLES {
            data.push_str(key);
            data.push('\n');
            if key == "jobs" {
                data.push_str("1\n1\n");
            }
        }
        data
    }

    #[test]
    fn exact_counts_and_denials_come_from_rows_only() {
        let stream = fixture() + "done\n";
        let report = summarize(stream.as_bytes(), None).unwrap();
        assert_eq!(report["summary"]["counts"]["jobs"], 2);
        assert_eq!(report["summary"]["counts"]["auth_users"], 0);
        assert_eq!(report["summary"]["rls"]["jobs"], true);
        assert_eq!(
            report["summary"]["protection"]["anon_cannot_read_limits"],
            false
        );
        assert_eq!(
            report["summary"]["protection"]["authenticated_cannot_update_documents"],
            true
        );
        assert_eq!(report["collation"]["locale"], "en-US");
        for bad in [
            fixture(),
            stream.replace("jobs\n", ""),
            stream.replace("1\n1\n", "3\n"),
            stream + "unexpected",
        ] {
            assert!(summarize(bad.as_bytes(), None).is_err());
        }
    }

    #[test]
    fn streamed_journal_exceeds_old_metadata_cap_and_rejects_extra_statements() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("supabase/migrations");
        std::fs::create_dir_all(&dir).unwrap();
        let source = "x".repeat(4 * 1024 * 1024 + 1);
        std::fs::write(dir.join("20261111000000_example.sql"), &source).unwrap();
        for extra in [false, true] {
            let mut statements = vec![source.as_str()];
            if extra {
                statements.push("unreviewed");
            }
            let row = json!({"version":"20261111000000","statements":statements});
            let input = format!("{}journal\n{row}\ndone\n", fixture());
            assert_eq!(
                summarize(input.as_bytes(), Some(root.path())).is_ok(),
                !extra
            );
        }
    }
}
