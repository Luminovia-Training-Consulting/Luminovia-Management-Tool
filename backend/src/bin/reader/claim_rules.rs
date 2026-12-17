//! Writer-only facts on the specific authorized job, lecturer and request.
//! All admission decisions are in the claim command. No names or prices.
#[path = "claim_rules/context.rs"]
mod context;
#[path = "claim_rules_dao.rs"]
mod dao;
use std::io::{self, Write};
#[path = "claim_rules/hooks.rs"]
mod hooks;

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    use luminovia_backend::invoice_repository::{job_lock_statement, windows_statement};
    let context = context::context(login);
    dao::write_views(out, &context, &windows_statement(), &job_lock_statement())?;
    hooks::install(out, login)
}

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    hooks::trigger_pins()
}

#[test]
fn installer_gates_the_backend_and_previous_claim_statements() {
    let mut output = Vec::new();
    install(&mut output, "claim_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let windows = luminovia_backend::invoice_repository::windows_statement();
    let job_lock = luminovia_backend::invoice_repository::job_lock_statement();
    assert!(windows.ends_with(r#"FROM "private"."claim_rule_windows""#));
    assert!(job_lock.ends_with(r#"FROM "private"."claim_rule_locked_job" FOR UPDATE"#));

    let (context, rest) = output
        .split_once("create or replace view private.claim_rule_windows ")
        .unwrap();
    let (windows_view, rest) = rest
        .split_once("create or replace view private.claim_rule_locked_job ")
        .unwrap();
    let lock_view = rest.split_once("with local check option").unwrap().0;
    assert!(!context.contains(dao::LEGACY_WINDOWS_HASH));
    for (view, current, hash, other) in [
        (
            windows_view,
            windows,
            dao::LEGACY_WINDOWS_HASH,
            dao::LEGACY_JOB_LOCK_HASH,
        ),
        (
            lock_view,
            job_lock,
            dao::LEGACY_JOB_LOCK_HASH,
            dao::LEGACY_WINDOWS_HASH,
        ),
    ] {
        assert!(view.contains(&current));
        assert!(view.contains(hash));
        assert!(!view.contains(other));
        assert!(view.contains("pg_catalog.current_query()"));
        assert!(view.contains("pg_catalog.sha256("));
    }
    let normalized = windows_view
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(normalized.contains("AS MATERIALIZED"));
    assert!(windows_view.contains("LEFT JOIN LATERAL"));
    assert!(dao::pinned("", dao::LEGACY_WINDOWS_HASH).is_err());
    assert!(dao::pinned("invalid", "bad-hash").is_err());
}
