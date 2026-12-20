//! Offline provisioning for the dedicated file worker login. The HTTP
//! reader/writer login has no relation to this service-only scope.
#[path = "file_worker_dao.rs"]
mod dao;
pub(crate) use dao::write_website_attachments_ddl;
use std::io::{self, Write};

use sea_query::Expr;
#[path = "file_worker/access.rs"]
mod access;

pub(super) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login)?;
    dao::write_read_view(
        out,
        "file_worker_installation",
        access::installation(login),
        false,
    )?;
    dao::write_website_attachments_ddl(out)?;
    for (name, query) in reads() {
        dao::write_read_view(out, &format!("file_worker_{name}"), query, false)?;
    }
    for (name, query, grants) in writes() {
        dao::write_scoped_mutation_view(out, name, query, grants)?;
    }
    version_guards(
        out,
        "file_worker_scan_version",
        "file_worker_version_guards",
    )
}

/// The source is the worker's existing, lease-bound write view. Expose
/// exactly two facts about that version and no commercial record contents.
pub(super) fn version_guards(
    out: &mut impl Write,
    source: &'static str,
    name: &'static str,
) -> io::Result<()> {
    dao::write_read_view(out, name, access::guards(source), true)
}

#[path = "file_worker/audits.rs"]
mod audits;
#[path = "file_worker/contracts.rs"]
mod contracts;
#[path = "file_worker/evidence.rs"]
mod evidence;
#[path = "file_worker/mutations.rs"]
mod mutations;
#[path = "file_worker/paths.rs"]
mod paths;
#[path = "file_worker/scope.rs"]
mod scope;

fn reads() -> Vec<(&'static str, sea_query::SelectStatement)> {
    vec![
        ("request", scope::request()),
        ("fence_facts", scope::fence_facts()),
        ("origin", scope::origin()),
        ("retained", scope::retained()),
        ("audit_profile", scope::audit_profile()),
        ("learning_path", paths::learning_path()),
        ("submission_path", paths::submission_path()),
        ("evidence", evidence::evidence()),
        ("wiki_path", paths::wiki_path()),
    ]
}

fn writes() -> Vec<(&'static str, sea_query::SelectStatement, &'static str)> {
    let mut statements = mutations::writes();
    statements.extend(contracts::writes());
    statements.extend(audits::writes());
    statements
}

fn column(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

#[test]
fn file_worker_installer_scopes_writes_and_keeps_website_registry_private() {
    for invalid in [
        "",
        "service_role",
        "authenticated",
        "postgres",
        "file-worker",
        "a;",
    ] {
        let mut output = Vec::new();
        assert!(service_views(&mut output, invalid).is_err());
        assert!(output.is_empty());
    }
    let mut output = Vec::new();
    service_views(&mut output, "file_worker_login").unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains(r#""public"."profile_avatars""#));
    assert!(!sql.contains("grant select on private.file_worker_website_attachments"));
    for (name, _, grants) in writes() {
        let key = format!("create or replace view private.file_worker_{name} ");
        let view = sql.split_once(&key).unwrap().1.split_once(';').unwrap().0;
        assert!(
            view.contains(r#""private"."file_worker_installation""#),
            "{name}"
        );
        assert!(view.contains("with local check option"), "{name}");
        assert!(sql.contains(&format!(
            "grant {grants} on private.file_worker_{name} to service_role;"
        )));
    }
}
