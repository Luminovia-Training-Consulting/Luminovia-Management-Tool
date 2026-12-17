//! Offline provisioning for the dedicated file worker login. The HTTP
//! reader/writer login has no relation to this service-only scope.
use std::io::{self, Write};

use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
#[path = "file_worker/access.rs"]
mod access;

pub(super) fn worker_session(login: &str) -> Expr {
    Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login.to_owned()).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq("service_role"))
        .and(crate::commands::setting("role").eq("service_role"))
}

pub(super) fn validate_login(login: &str) -> io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login.starts_with(|c: char| c.is_ascii_lowercase())
        || !login
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        || matches!(
            login,
            "anon"
                | "postgres"
                | "supabase_admin"
                | "authenticated"
                | "authenticator"
                | "service_role"
        )
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid file worker login",
        ));
    }

    Ok(())
}

pub(super) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    validate_login(login)?;
    let installation = access::installation(login).to_string(PostgresQueryBuilder);
    writeln!(out,"create or replace view private.file_worker_installation with (security_barrier=true) as {installation};
        revoke all on private.file_worker_installation from public,anon,authenticated,service_role;
        grant select on private.file_worker_installation to service_role;")?;

    // The website intake table is optional on dedicated installations. The
    // worker only sees its boolean relationship to the exact wiki attachment.
    let registry = Query::select()
        .expr_as(
            Expr::from(
                Func::cust("pg_catalog.to_regclass").arg("private.website_enquiry_attachments"),
            )
            .is_not_null(),
            "file_worker_website_registry",
        )
        .to_string(PostgresQueryBuilder);
    let registered = Query::select()
        .column("document_id")
        .from(("private", "website_enquiry_attachments"))
        .to_string(PostgresQueryBuilder);
    let empty = Query::select()
        .expr_as(
            Expr::val(Option::<String>::None).cast_as("uuid"),
            "document_id",
        )
        .and_where(Expr::val(false))
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"{registry} \gset
\if :file_worker_website_registry
create or replace view private.file_worker_website_attachments with (security_barrier=true) as
{registered};
\else
create or replace view private.file_worker_website_attachments with (security_barrier=true) as
{empty};
\endif
revoke all on private.file_worker_website_attachments from public,anon,authenticated,service_role;"#
    )?;
    for (name, query) in reads() {
        let query = query.to_string(PostgresQueryBuilder);
        writeln!(out,"create or replace view private.file_worker_{name} with (security_barrier=true) as {query};
        revoke all on private.file_worker_{name} from public,anon,authenticated,service_role;
        grant select on private.file_worker_{name} to service_role;")?;
    }
    for (name, mut query, grants) in writes() {
        let installed = Query::select()
            .expr(1)
            .from(("private", "file_worker_installation"))
            .take();
        let query = query
            .and_where(Expr::exists(installed))
            .to_string(PostgresQueryBuilder);
        writeln!(
            out,
            "create or replace view private.file_worker_{name} with (security_barrier=true) as
        {query} with local check option;
        revoke all on private.file_worker_{name} from public,anon,authenticated,service_role;
        grant {grants} on private.file_worker_{name} to service_role;"
        )?;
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
    let query = access::guards(source).to_string(PostgresQueryBuilder);
    writeln!(
        out,
        "create or replace view private.{name} with (security_barrier=true) as
        {query};
        revoke all on private.{name} from public,anon,authenticated,service_role;
        grant select on private.{name} to service_role;"
    )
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
