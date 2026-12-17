//! Offline provisioning for a dedicated NOINHERIT LTI worker login.
//! Never provision the reader login or PostgREST authenticator here.
use sea_query::{PostgresQueryBuilder, SelectStatement};
use std::io::{self, Write};

#[path = "launch_worker/registration.rs"]
mod registration;
#[path = "launch_worker/roster.rs"]
mod roster;
#[path = "launch_worker/scope.rs"]
mod scope;
#[path = "launch_worker/tool.rs"]
mod tool;
#[path = "launch_worker/write.rs"]
mod write;

fn view(out: &mut impl Write, name: &str, query: &SelectStatement, rights: &str) -> io::Result<()> {
    let rows = query.to_string(PostgresQueryBuilder);
    let check = if rights.contains("insert") || rights.contains("update") {
        " with cascaded check option"
    } else {
        ""
    };
    writeln!(
        out,
        "create or replace view private.lw_{name} with (security_barrier=true) as {rows}{check};
 revoke all on private.lw_{name} from public,anon,authenticated,service_role;
 grant {rights} on private.lw_{name} to service_role;"
    )
}
pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    crate::worker_login::validate_login(login)
        .map_err(|error| io::Error::new(error.kind(), "invalid LTI worker login"))?;
    let initial = [
        (
            "identity",
            scope::identity(login),
            "select,update(installation_id)",
        ),
        ("request", scope::request(), "select"),
        ("course", scope::course(), "select"),
        ("tool", tool::tool(), "select,update(id)"),
        ("authorized", tool::authorized(), "select"),
    ];
    for (name, query, rights) in initial
        .into_iter()
        .chain(write::before_roster())
        .chain(roster::statements())
        .chain(write::after_roster())
    {
        view(out, name, &query, rights)?;
    }
    registration::install(out)
}

#[test]
fn launch_worker_keeps_proof_scope_and_both_session_branches() {
    let course = scope::course().to_string(PostgresQueryBuilder);
    assert!(course.contains(r#""g"."token_hash" = "q"."proof""#));
    assert!(course.contains(r#""q"."deployment" IS NULL"#));
    let tool = tool::tool().to_string(PostgresQueryBuilder);
    assert!(tool.contains(r#""k"."registration_version" = "t"."version""#));
    assert!(tool.contains(r#""k"."token_hash" = "c"."proof""#));
    assert!(tool.contains("scope/contextmembership.readonly"));
    let mut buffer = Vec::new();
    service_views(&mut buffer, "launch_fixture").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert_eq!(
        sql.matches("create or replace view private.lw_session ")
            .count(),
        2
    );
    assert!(sql.contains(r"\if :native_sessions"));
    assert!(sql.contains(r#"CAST(NULL AS uuid) AS "id" WHERE FALSE"#));
    assert_eq!(
        service_views(&mut Vec::new(), "service_role")
            .unwrap_err()
            .to_string(),
        "invalid LTI worker login"
    );
}
