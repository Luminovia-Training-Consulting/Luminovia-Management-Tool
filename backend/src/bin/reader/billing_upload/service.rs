//! Offline worker provisioning only. Use a dedicated NOINHERIT login
//! that can SET ROLE service_role, never an HTTP reader or writer login.
use crate::worker_login::validate_login;
use sea_query::PostgresQueryBuilder;
use std::io::{self, Write};

#[path = "audit.rs"]
mod audit;
#[path = "authorized.rs"]
mod authorized;
#[path = "locks.rs"]
mod locks;
#[path = "scope.rs"]
mod scope;
#[path = "version.rs"]
mod version;

pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    validate_login(login)
        .map_err(|error| io::Error::new(error.kind(), "invalid billing worker login"))?;
    let definitions = [
        ("scope", scope::statement(login), "select", ""),
        ("authorized", authorized::statement(), "select", ""),
        (
            "profile",
            locks::profile(),
            "select,update(id)",
            " with local check option",
        ),
        (
            "lease",
            locks::lease(),
            "select,update(id)",
            " with local check option",
        ),
        (
            "document",
            locks::document(),
            "select,update(status)",
            " with local check option",
        ),
        (
            "version",
            version::statement(),
            "select,update(status,sha256,scanner_version)",
            " with local check option",
        ),
        (
            "audit",
            audit::statement(),
            "insert",
            " with local check option",
        ),
    ];
    for (name, query, permissions, check) in definitions {
        let query = query.to_string(PostgresQueryBuilder);
        writeln!(
            out,
            "create or replace view private.billing_worker_{name} with (security_barrier=true) as
 {query}{check};
 revoke all on private.billing_worker_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.billing_worker_{name} to service_role;"
        )?;
    }
    Ok(())
}

#[test]
fn billing_worker_keeps_session_and_receipt_fences() {
    let mut buffer = Vec::new();
    service_views(&mut buffer, "billing_fixture").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    assert_eq!(sql.matches("with local check option").count(), 5);
    assert_eq!(sql.matches(" to service_role;").count(), 7);
    for expected in [
        "SESSION_USER",
        "CURRENT_USER",
        "'billing_fixture'",
        "luminovia.billing_lease",
        r#""r"."owner_id" = "v"."uploaded_by""#,
        r#""v"."scanner_version" = "w"."scanner""#,
        r#""f"."path" = "v"."object_path""#,
    ] {
        assert!(sql.contains(expected), "missing {expected}");
    }
    assert!(service_views(&mut Vec::new(), "service_role").is_err());
}
