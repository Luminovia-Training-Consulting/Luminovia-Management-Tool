//! Ported from `scripts/operations-lint-db-tests.mjs`.
//! Reproduce strict SQL body diagnostics in an owned disposable database. This
//! complements, never replaces, the canonical CLI lint/advisor and trigger gates.

use std::collections::BTreeSet;

use serde_json::json;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::read_migration_text;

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
async fn db_operations_lint() {
    if !qa::require_portal_test_mode("db_operations_lint") {
        return;
    }

    let sources = [
        "20261116121554_course_readiness.sql",
        "20261116121556_internal_support_desk.sql",
        "20261116121558_replacement_marketplace.sql",
        "20261116121600_attendance_delivery.sql",
        "20261116121603_operations_notification_integration.sql",
        "20261116121605_operational_module_notification_handover_integration.sql",
        "20261116143242_website_enquiry_intake.sql",
    ];
    let mut names = BTreeSet::new();
    for file in sources {
        let source = read_migration_text(file).expect("operational migration must exist");
        extract_private_function_names(source, &mut names);
    }
    assert!(
        !names.is_empty(),
        "The new operational implementations must be included, not an empty lint list"
    );

    with_default_test_database("operational_body_lint", move |db| async move {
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
            .ok_or_else(|| QaError::new("Expected JSON array of operational functions"))?;
        assert!(
            functions.len() >= 20,
            "The new operational implementations must be included, not an empty lint list"
        );
        for signature in functions {
            let sig = signature
                .as_str()
                .ok_or_else(|| QaError::new("Expected function signature string"))?;
            let diagnostics = db
                .sql_json(&format!(
                    "select coalesce(jsonb_agg(to_jsonb(t)),'[]') from extensions.plpgsql_check_function_tb({}::regprocedure) t",
                    q(sig),
                ))
                .await?;
            assert_eq!(diagnostics, json!([]), "{sig}: {diagnostics}");
        }
        println!(
            "PASS Strict PL/pgSQL body checks: {} operational non-trigger functions, zero warnings/errors; canonical trigger/advisor checks remain required",
            functions.len()
        );
        Ok(())
    })
    .await
    .expect("db_operations_lint failed");
}
