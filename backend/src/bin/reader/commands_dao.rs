//! View DDL templates and session-user gate helpers for `commands`.
use std::io::{self, Write};

pub(super) fn session_gate(login: Option<&str>) -> String {
    // Must match exact `session_user='...'::name` text expected by downstream activity views and tests.
    login.map_or_else(|| "false".into(), |s| format!("session_user='{s}'::name"))
}

pub(super) fn write_guard_view(out: &mut impl Write, name: &str, rows: &str) -> io::Result<()> {
    // Security-barrier view DDL and REVOKE/GRANT cannot be expressed via sea-query.
    writeln!(
        out,
        "create or replace view private.{name} with (security_barrier=true) as
        {rows};
        revoke all on private.{name} from public,anon,service_role,authenticated;
        grant select on private.{name} to authenticated;"
    )
}

pub(super) fn write_writer_read_view(
    out: &mut impl Write,
    name: &str,
    rows: &str,
    has_login: bool,
) -> io::Result<()> {
    // Security-barrier view DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT require static DDL.
    writeln!(
        out,
        "create or replace view private.{name} with (security_barrier=true) as
                {rows} with local check option;
                revoke all on private.{name} from public,anon,service_role,authenticated;"
    )?;
    if has_login {
        writeln!(out, "grant select on private.{name} to authenticated;")?;
    }
    Ok(())
}

pub(super) fn write_command_view(
    out: &mut impl Write,
    name: &str,
    fields: &str,
    table: &str,
    gate: &str,
    permission: &str,
    restriction: &str,
) -> io::Result<()> {
    // View DDL wraps arbitrary fixed projection expressions (`fields`) and table aliases (`table`).
    writeln!(
        out,
        "create or replace view private.{name} with (security_barrier=true) as
                select {fields} from {table}
                where {gate} and ({permission}) and ({restriction}) with local check option;
                revoke all on private.{name} from public,anon,service_role,authenticated;"
    )
}

pub(super) fn write_command_grant(
    out: &mut impl Write,
    name: &str,
    permissions: &str,
) -> io::Result<()> {
    // GRANT DDL cannot be expressed via sea-query.
    writeln!(
        out,
        "grant {permissions} on private.{name} to authenticated;"
    )
}
