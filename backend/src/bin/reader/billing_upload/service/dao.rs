//! View DDL and grant helpers for the billing worker service boundary.
use sea_query::{PostgresQueryBuilder, SelectStatement};
use std::io::{self, Write};

pub(super) struct ViewGrant {
    pub name: &'static str,
    pub query: SelectStatement,
    pub permissions: &'static str,
    pub check: &'static str,
}

// View definitions pair sea-query SELECTs with static PostgreSQL ACL/check-option clauses.
pub(super) fn write_view(out: &mut impl Write, view: ViewGrant) -> io::Result<()> {
    let query = view.query.to_string(PostgresQueryBuilder);
    let name = view.name;
    let check = view.check;
    let permissions = view.permissions;
    // Security-barrier view DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT require static DDL.
    writeln!(
        out,
        "create or replace view private.billing_worker_{name} with (security_barrier=true) as
 {query}{check};
 revoke all on private.billing_worker_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.billing_worker_{name} to service_role;"
    )
}

pub(super) const LOCAL_CHECK: &str = " with local check option";
pub(super) const GRANT_SELECT: &str = "select";
pub(super) const GRANT_LOCK_ID: &str = "select,update(id)";
pub(super) const GRANT_DOCUMENT_STATUS: &str = "select,update(status)";
pub(super) const GRANT_VERSION_SCAN: &str = "select,update(status,sha256,scanner_version)";
pub(super) const GRANT_INSERT: &str = "insert";
