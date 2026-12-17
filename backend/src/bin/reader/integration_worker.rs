//! Offline provisioning for a dedicated NOINHERIT company integration worker login.
//! Never provision the reader login or PostgREST authenticator here.
use sea_query::{PostgresQueryBuilder, SelectStatement};
use std::io::{self, Write};

#[path = "integration_worker/audit.rs"]
mod audit;
#[path = "integration_worker/enrol.rs"]
mod enrol;
#[path = "integration_worker/identity.rs"]
mod identity;
#[path = "integration_worker/report.rs"]
mod report;
#[path = "integration_worker/scope.rs"]
mod scope;

fn view(out: &mut impl Write, name: &str, query: &SelectStatement, rights: &str) -> io::Result<()> {
    let rows = query.to_string(PostgresQueryBuilder);
    let check = if rights.contains("insert") || rights.contains("update") {
        " with cascaded check option"
    } else {
        ""
    };
    writeln!(
        out,
        "create or replace view private.ciw_{name} with (security_barrier=true) as {rows}{check};
 revoke all on private.ciw_{name} from public,anon,authenticated,service_role;
 grant {rights} on private.ciw_{name} to service_role;"
    )
}

pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login).map_err(|error| {
        io::Error::new(error.kind(), "invalid company integration worker login")
    })?;
    for (name, query, rights) in [
        (
            "identity",
            identity::identity(login),
            "select,update(installation_id)",
        ),
        ("credential", identity::credential(), "select"),
        ("company", scope::company(), "select,update(id)"),
        (
            "key",
            scope::key(),
            "select,update(window_started_at,window_requests,last_used_at)",
        ),
        ("scope", scope::scope(), "select"),
        ("index", scope::index(), "select"),
        ("run", scope::run(), "select,update(id)"),
        ("platform", report::platform(), "select,update(singleton)"),
        (
            "premium",
            report::premium(),
            "select,update(organisation_id)",
        ),
        ("access", report::access(), "select"),
        ("sessions", report::sessions(), "select"),
        ("report", report::report(), "select"),
        ("profile", enrol::profile(), "select,update(id)"),
        ("role", enrol::role(), "select,update(user_id)"),
        ("membership", enrol::membership(), "select,update(user_id)"),
        ("target", enrol::target(), "select"),
        ("prior", enrol::prior(), "select,update(course_run_id)"),
        ("enrol", enrol::enrol(), "select,insert"),
    ] {
        view(out, name, &query, rights)?;
    }
    view(out, "audit", &audit::audit(), "insert")?;
    view(
        out,
        "journal_source",
        &audit::journal(login)?,
        "insert(actor_id,action,resource_id,details),select(id,actor_id,action,resource_id,created_at)",
    )?;
    for (name, query, rights) in [
        ("rooms", audit::rooms(), "select,update(id)"),
        (
            "origins",
            audit::origins(),
            "select,insert,update(assignment,manual,unknown)",
        ),
        (
            "members",
            audit::members(),
            "select,insert(room_id,user_id),update(joined_at,removed_at)",
        ),
    ] {
        view(out, name, &query, rights)?;
    }
    super::writers::install_capacity_worker(out, login)
}

#[test]
fn integration_worker_pins_credentials_and_journal_source() {
    let identity = identity::identity("integration_fixture").to_string(PostgresQueryBuilder);
    assert!(identity.contains("SESSION_USER") && identity.contains("'integration_fixture'"));
    let scope = scope::scope().to_string(PostgresQueryBuilder);
    assert!(scope.contains("luminovia.ciw_used"));
    assert!(scope.contains("BETWEEN 1 AND 60"));
    let credential = identity::credential().to_string(PostgresQueryBuilder);
    assert!(credential.contains("luminovia.ciw_proof"));
    assert!(credential.contains("email_confirmed_at"));
    let mut buffer = Vec::new();
    service_views(&mut buffer, "integration_fixture").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert!(sql.contains("private.ciw_journal_source"));
    assert!(sql.contains("'integration_key_id'"));
    assert!(sql.contains("grant select,insert(room_id,user_id),update(joined_at,removed_at) on private.ciw_members to service_role;"));
}
