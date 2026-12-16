//! Offline migration of journal producers. Companion projections can return
//! source facts only inside their signed mutation. Legacy and nested writes
//! retain their original triggers, including the upload transition predicate.
#[path = "../../invoice_repository/oversight/actions.rs"]
mod actions;
use super::{
    audit_producers::{self, Hook},
    commands::Definition,
};
use luminovia_backend::admin_activity as sql;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

/// Bind the trigger and write to the same identity and statement test.
fn gate<'a>(login: &str, role: &str, queries: impl Iterator<Item = &'a str>) -> String {
    let hashes = queries
        .map(|q| format!("'{:x}'", Sha256::digest(q.as_bytes())))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "({login}) and current_user='{role}'::name and pg_trigger_depth()=0
 and encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})"
    )
}

/// Preserve the original insert-only interface. The sibling can use RETURNING
/// for generated IDs and timestamps only inside the approved
/// SQL. Reinstalling in reader-only mode also disables the sibling.
pub(super) fn source(
    out: &mut impl Write,
    login: &str,
    permission: &str,
    name: &str,
    (_, fields, table, restriction, grants): Definition,
    enabled: bool,
) -> io::Result<()> {
    let mut statements = sql::audits()
        .filter_map(|(view, query)| (view == name).then_some(query))
        .peekable();
    if statements.peek().is_none() {
        return Ok(());
    }
    let expected = format!("insert({fields})");
    if !matches!(table, "public.audit_events" | "public.audit_events a")
        || (grants != "insert" && grants != expected)
    {
        return Err(io::Error::other("unexpected audit source privileges"));
    }
    let signed = gate(login, "authenticated", statements);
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

/// The same Rust catalogue drives dashboard filters and writes. Permissions
/// granted for limited reading cannot alter the set of facts recorded.
pub(super) fn commands(out: &mut impl Write, login: &str) -> io::Result<()> {
    let writer = format!("session_user='{login}'::name");
    let signed = gate(&writer, "authenticated", sql::audits().map(|(_, q)| q));
    // The scoped file publisher binds its actor separately and has no user JWT.
    // Its signed statement must still resolve the licensed active administrator.
    let publisher = gate(
        &writer,
        "authenticated",
        sql::audits().filter_map(|(name, query)| (name == "pwa_publish_audit").then_some(query)),
    );
    let labels = actions::allowed(true)
        .iter()
        .map(|label| format!("'{}'", label.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",");
    writeln!(out, "create or replace view private.journal_actions with (security_barrier=true) as
 select unnest(array[{labels}]::text[]) as action where {writer} and current_user='authenticated'::name;
 revoke all on private.journal_actions from public,anon,authenticated,service_role;
 grant select on private.journal_actions to authenticated;
 create or replace view private.journal_event with (security_barrier=true) as
 select id,actor_id,action,resource_id,created_at,changed_fields from private.administration_activity
 where {signed}
 and (changed_fields is null or (action='academy.white_label.changed'
 and changed_fields <@ array['name','short_name','theme_color','support_url','privacy_url','legal_url','terms_url']::text[]))
 and case when {publisher} then actor_id in(select id from private.pwa_publisher)
 else actor_id=auth.uid() end with local check option;
 revoke all on private.journal_event from public,anon,authenticated,service_role;
 grant insert(id,actor_id,action,resource_id,created_at,changed_fields) on private.journal_event to authenticated;")?;
    audit_producers::mark(out, "private.journal_event", login)?;
    audit_producers::install(out, login)?;

    let signed = gate(
        &writer,
        "authenticated",
        [sql::ISSUE, sql::REVOKE].into_iter().chain(luminovia_backend::invoice_repository::support_grant_signatures()),
    );
    writeln!(
        out,
        "create or replace view private.journal_support with (security_barrier=true) as
 select actor_id,action,resource_id from private.administration_activity where {signed}
 and actor_id=auth.uid() and action in ('academy.support.granted','academy.support.revoked')
 and resource_id in(select grant_id from private.academy_support_actor where local_admin)
 with local check option;
 revoke all on private.journal_support from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id) on private.journal_support to authenticated;"
    )?;
    Hook {
        table: "private.academy_support_grants",
        event: "INSERT OR UPDATE OF revoked_at",
        name: "capture_support_grant_activity",
        routine: "capture_support_grant_activity",
        digest: "88333567ff3f1b92d1421148cacaff4502921005b3935007b0c80b43a2300399",
        condition: "",
    }
    .install(out, login, &signed)
}

fn worker(login: &str) -> String {
    format!("session_user='{login}'::name and current_setting('role',true)='service_role'")
}

/// Called inside the entry worker's optional website installation block.
pub(super) fn enquiry(out: &mut impl Write, login: &str) -> io::Result<()> {
    let signed = gate(
        &worker(login),
        "service_role",
        [
            sql::ENQUIRY,
            luminovia_backend::invoice_repository::worker_receipts_dao::enquiry_signature(),
        ]
        .into_iter(),
    );
    writeln!(out, "create or replace view private.journal_enquiry with (security_barrier=true) as
 select action,resource_id from private.administration_activity where {signed}
 and actor_id is null and action='enquiry.received' and resource_id is not null
 and exists(select from private.entry_worker_scope where operation='receive_website_enquiry' and edition='internal')
 with local check option;
 revoke all on private.journal_enquiry from public,anon,authenticated,service_role;
 grant insert(action,resource_id) on private.journal_enquiry to service_role;")?;
    Hook {
        table: "private.website_enquiries",
        event: "INSERT",
        name: "admin_activity_received_enquiry",
        routine: "admin_activity_record_enquiry",
        digest: "dcf37992f935054844010b81864044de2bf96b452698e7e05b5523d251daaf2f",
        condition: "",
    }
    .install(out, login, &signed)
}

/// The CTE joins the pre-update snapshot only for a version returned by the
/// worker's guarded UPDATE. If a different scanner login is still deployed,
/// the origin is empty for it and the original hook remains responsible.
pub(super) fn upload(out: &mut impl Write, login: &str) -> io::Result<()> {
    let signed = gate(
        &worker(login),
        "service_role",
        [
            sql::FILE,
            sql::LEARNING,
            sql::BILLING,
            luminovia_backend::invoice_repository::scoped_worker_dao::scan_signature(),
        ]
        .into_iter()
        .chain(luminovia_backend::invoice_repository::scoped_worker_dao::upload_signatures()),
    );
    writeln!(
        out,
        "create or replace view private.journal_upload_origin with (security_barrier=true) as
 select v.id,v.uploaded_by,v.document_id from public.document_versions v
 join public.documents d on d.id=v.document_id and d.current_version_id=v.id
 where {signed} and v.status is distinct from 'clean' and d.deleted_at is null
 and d.scope in ('personal','job_before','job_after')
 and d.kind in ('material','invoice','participant_submission');
 revoke all on private.journal_upload_origin from public,anon,authenticated,service_role;
 grant select on private.journal_upload_origin to service_role;
 create or replace view private.journal_upload with (security_barrier=true) as
 select actor_id,action,resource_id from private.administration_activity where {signed}
 and action='document.uploaded' and resource_id is not null with local check option;
 revoke all on private.journal_upload from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id) on private.journal_upload to service_role;"
    )?;
    Hook {
        table: "public.document_versions",
        event: "UPDATE OF status",
        name: "admin_activity_clean_upload",
        routine: "admin_activity_record_upload",
        digest: "03f5a230a9b0d247ba82b21a37987838e4ff1416047f1e3600d43c825b29b5be",
        condition: "(((old.status IS DISTINCT FROM new.status) AND (new.status = 'clean'::text) AND (new.sha256 ~ '^[0-9a-f]{64}$'::text) AND (new.scanner_version IS NOT NULL)))",
    }.install(out, login, &signed)
}
