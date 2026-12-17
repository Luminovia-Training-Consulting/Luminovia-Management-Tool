//! Offline worker provisioning only. Use a dedicated NOINHERIT login
//! that can SET ROLE service_role, never an HTTP reader or writer login.
use std::io::{self, Write};
#[path = "intake.rs"]
mod intake;
#[path = "paper_dao.rs"]
mod paper_dao;
#[path = "write_dao.rs"]
mod write_dao;

#[path = "authorized_dao.rs"]
mod authorized_dao;
#[path = "facts.rs"]
mod facts;
#[path = "submission_gate.rs"]
mod submission_gate;
#[path = "window_dao.rs"]
mod window_dao;
#[path = "window_versions.rs"]
mod window_versions;

use sea_query::{Expr, Query, SelectStatement};

fn column(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn existence_query(
    schema: &'static str,
    table: &'static str,
    alias: &'static str,
) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as((schema, table), alias)
        .take()
}

pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login.starts_with(|c: char| c.is_ascii_lowercase())
        || !login
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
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
            "invalid learning worker login",
        ));
    }
    let uploader = intake::uploader(login).to_string(sea_query::PostgresQueryBuilder);
    writeln!(out,"create or replace view private.scan_worker_uploader with (security_barrier=true) as {uploader};
 revoke all on private.scan_worker_uploader from public,anon,authenticated,service_role;
 grant select on private.scan_worker_uploader to service_role;")?;
    for (name, query) in [
        ("scope", intake::scope(login)),
        ("facts", facts::statement()),
        ("window_versions", window_versions::statement()),
        ("window", window_dao::statement()),
        ("paper_versions", paper_dao::statement()),
        ("authorized", authorized_dao::statement()),
    ] {
        let query = query.to_string(sea_query::PostgresQueryBuilder);
        writeln!(out,"create or replace view private.learning_worker_{name} with (security_barrier=true) as {query};
 revoke all on private.learning_worker_{name} from public,anon,authenticated,service_role;
 grant select on private.learning_worker_{name} to service_role;")?;
    }
    for write_dao::Access {
        name,
        query,
        grants: permissions,
    } in write_dao::definitions()
    {
        let query = query.to_string(sea_query::PostgresQueryBuilder);
        writeln!(
            out,
            "create or replace view private.learning_worker_{name} with (security_barrier=true) as
 {query} with local check option;
 revoke all on private.learning_worker_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.learning_worker_{name} to service_role;"
        )?;
    }
    super::super::file_worker::version_guards(
        out,
        "learning_worker_version",
        "learning_worker_version_guards",
    )
}
