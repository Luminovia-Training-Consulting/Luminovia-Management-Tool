//! Offline provisioning only. Use a dedicated NOINHERIT login
//! that can SET ROLE service_role, never an HTTP reader or writer login.
#[path = "service_dao.rs"]
mod dao;
use crate::worker_login::validate_login;
use dao::{
    GRANT_DOCUMENT_STATUS, GRANT_INSERT, GRANT_LOCK_ID, GRANT_SELECT, GRANT_VERSION_SCAN,
    LOCAL_CHECK, ViewGrant, write_view,
};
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
        ViewGrant {
            name: "scope",
            query: scope::statement(login),
            permissions: GRANT_SELECT,
            check: "",
        },
        ViewGrant {
            name: "authorized",
            query: authorized::statement(),
            permissions: GRANT_SELECT,
            check: "",
        },
        ViewGrant {
            name: "profile",
            query: locks::profile(),
            permissions: GRANT_LOCK_ID,
            check: LOCAL_CHECK,
        },
        ViewGrant {
            name: "lease",
            query: locks::lease(),
            permissions: GRANT_LOCK_ID,
            check: LOCAL_CHECK,
        },
        ViewGrant {
            name: "document",
            query: locks::document(),
            permissions: GRANT_DOCUMENT_STATUS,
            check: LOCAL_CHECK,
        },
        ViewGrant {
            name: "version",
            query: version::statement(),
            permissions: GRANT_VERSION_SCAN,
            check: LOCAL_CHECK,
        },
        ViewGrant {
            name: "audit",
            query: audit::statement(),
            permissions: GRANT_INSERT,
            check: LOCAL_CHECK,
        },
    ];
    for view in definitions {
        write_view(out, view)?;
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
