//! View DDL templates and trigger-gate formatting for `admin_activity`.
use super::audit_producers;
use std::io::{self, Write};

/// Bind the trigger and write to the same identity and statement test.
pub(super) fn gate<'a>(
    login: &str,
    role: &str,
    pins: &[&'static str],
    queries: impl Iterator<Item = &'a str>,
) -> String {
    let signed = audit_producers::signature_with_pins(pins, queries);
    // Trigger WHEN predicates match exact SQL fragments and cannot use sea-query builders.
    format!(
        "({login}) and current_user='{role}'::name and pg_trigger_depth()=0
 and {signed}"
    )
}

pub(super) struct SourceView<'a> {
    pub name: &'a str,
    pub table: &'a str,
    pub signed: &'a str,
    pub permission: &'a str,
    pub restriction: &'a str,
    pub expected: &'a str,
    pub enabled: bool,
}

/// Emit the companion `private.journal_{name}` view over `public.audit_events`.
pub(super) fn write_source_view(out: &mut impl Write, view: SourceView<'_>) -> io::Result<()> {
    let SourceView {
        name,
        table,
        signed,
        permission,
        restriction,
        expected,
        enabled,
    } = view;
    // View DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT cannot be expressed via sea-query.
    writeln!(
        out,
        "create or replace view private.journal_{name} with (security_barrier=true) as
 select id,actor_id,action,resource_id,details,created_at from {table}
 where {signed} and ({permission}) and ({restriction}) with local check option;
 revoke all on private.journal_{name} from public,anon,authenticated,service_role;"
    )?;
    if enabled {
        writeln!(
            out,
            "revoke select(details) on private.journal_{name} from authenticated;
 grant {expected},select(id,actor_id,action,resource_id,created_at)
 on private.journal_{name} to authenticated;"
        )?;
    }
    Ok(())
}

/// Emit `journal_actions`, `journal_event`, and `journal_support` views.
pub(super) fn write_command_views(
    out: &mut impl Write,
    labels: &str,
    event: &str,
) -> io::Result<()> {
    // Security-barrier view DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT require static DDL.
    writeln!(
        out,
        "create or replace view private.journal_actions with (security_barrier=true) as
 {labels};
 revoke all on private.journal_actions from public,anon,authenticated,service_role;
 grant select on private.journal_actions to authenticated;
 create or replace view private.journal_event with (security_barrier=true) as
 {event} with local check option;
 revoke all on private.journal_event from public,anon,authenticated,service_role;
 grant insert(id,actor_id,action,resource_id,created_at,changed_fields) on private.journal_event to authenticated;"
    )
}

/// Emit a single security-barrier journal view with `WITH LOCAL CHECK OPTION` and grant.
pub(super) fn write_journal_insert_view(
    out: &mut impl Write,
    name: &str,
    rows: &str,
    columns: &str,
    role: &str,
) -> io::Result<()> {
    // Security-barrier view DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT require static DDL.
    writeln!(
        out,
        "create or replace view private.{name} with (security_barrier=true) as
 {rows} with local check option;
 revoke all on private.{name} from public,anon,authenticated,service_role;
 grant insert({columns}) on private.{name} to {role};"
    )
}

/// Emit `journal_upload_origin` and `journal_upload` views for the scan/upload worker.
pub(super) fn write_upload_views(out: &mut impl Write, origin: &str, rows: &str) -> io::Result<()> {
    // Security-barrier view DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT require static DDL.
    writeln!(
        out,
        "create or replace view private.journal_upload_origin with (security_barrier=true) as
 {origin};
 revoke all on private.journal_upload_origin from public,anon,authenticated,service_role;
 grant select on private.journal_upload_origin to service_role;
 create or replace view private.journal_upload with (security_barrier=true) as
 {rows} with local check option;
 revoke all on private.journal_upload from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id) on private.journal_upload to service_role;"
    )
}
