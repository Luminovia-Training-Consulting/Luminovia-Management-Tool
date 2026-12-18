//! Ported from `scripts/accounting-lint-db-tests.mjs`.
//! Reproduce actual strict function-body diagnostics on a disposable UUID
//! database. This complements the canonical CLI advisors and trigger checks.

use std::collections::BTreeSet;

use serde_json::json;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::{migration_names, read_migration_text};

fn extract_private_function_names(source: &str, names: &mut BTreeSet<String>) {
    for prefix in [
        "create function private.",
        "create or replace function private.",
    ] {
        let mut rest = source;
        while let Some(idx) = rest.find(prefix) {
            let after = &rest[idx + prefix.len()..];
            let fn_len = after
                .bytes()
                .take_while(|b| b.is_ascii_lowercase() || *b == b'_')
                .count();
            if fn_len > 0 && after.as_bytes().get(fn_len) == Some(&b'(') {
                names.insert(after[..fn_len].to_owned());
            }
            rest = &rest[idx + prefix.len()..];
        }
    }
}

#[tokio::test]
async fn db_accounting_lint() {
    if !qa::require_portal_test_mode("db_accounting_lint") {
        return;
    }

    // Lint the current bodies, including the company intake implementation that
    // replaced the original invoice registration body with a SQL wrapper.
    let files = migration_names().expect("migration archive must load");
    let mut sources = Vec::new();
    for descriptor in [
        "_accounting_interoperability.sql",
        "_company_invoice_intake.sql",
    ] {
        let owned: Vec<&str> = files
            .iter()
            .copied()
            .filter(|name| name.ends_with(descriptor))
            .collect();
        assert_eq!(
            owned.len(),
            1,
            "Exactly one {descriptor} migration is required"
        );
        sources.push(read_migration_text(owned[0]).expect("accounting migration must exist"));
    }
    let source = sources.join("\n");
    let mut names = BTreeSet::new();
    extract_private_function_names(&source, &mut names);
    assert!(
        !names.is_empty(),
        "Accounting functions, not an empty list, must be linted"
    );

    with_default_test_database("accounting_body_lint", move |db| async move {
        db.sql("create extension plpgsql_check with schema extensions")
            .await?;
        let quoted_names = names.iter().map(|n| q(n)).collect::<Vec<_>>().join(",");
        let functions = db
            .sql_json(&format!(
                "select jsonb_agg(p.oid::regprocedure::text order by p.oid::regprocedure::text) from pg_proc p join pg_language l on l.oid=p.prolang join pg_namespace n on n.oid=p.pronamespace where n.nspname='private' and l.lanname='plpgsql' and p.prorettype<>'trigger'::regtype and p.proname in({quoted_names})"
            ))
            .await?;
        let functions = functions
            .as_array()
            .ok_or_else(|| QaError::new("Expected JSON array of accounting functions"))?;
        assert!(
            functions.len() >= 10,
            "Accounting functions, not an empty list, must be linted"
        );
        for signature in functions {
            let sig = signature
                .as_str()
                .ok_or_else(|| QaError::new("Expected function signature string"))?;
            let diagnostics = db
                .sql_json(&format!(
                    "select coalesce(jsonb_agg(to_jsonb(t)),'[]'::jsonb) from extensions.plpgsql_check_function_tb({}::regprocedure) t",
                    q(sig),
                ))
                .await?;
            assert_eq!(diagnostics, json!([]), "{sig}: {diagnostics}");
        }
        println!(
            "PASS {} strict accounting PL/pgSQL bodies, zero errors/warnings; canonical trigger/advisor checks remain mandatory.",
            functions.len()
        );
        Ok(())
    })
    .await
    .expect("db_accounting_lint failed");
}
