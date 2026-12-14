//! Offline worker provisioning only. Use a dedicated NOINHERIT login
//! that can SET ROLE service_role, never an HTTP reader or writer login.
use std::io::{self, Write};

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
            "invalid billing worker login",
        ));
    }
    writeln!(out,"create or replace view private.billing_worker_scope with (security_barrier=true) as
 select d.id as document_id,v.id as version_id,v.uploaded_by as actor,d.owner_id,d.kind,l.id as lease_id,
 nullif(current_setting('luminovia.billing_sha256',true),'') as digest,
 nullif(current_setting('luminovia.billing_scanner',true),'') as scanner
 from private.installation_identity i cross join public.documents d
 join public.document_versions v on v.document_id=d.id
 join private.deletion_upload_leases l on l.document_id=d.id and l.version_id=v.id
 where session_user='{login}'::name and current_user='service_role' and current_setting('role',true)='service_role'
 and i.singleton and i.edition='internal'
 and i.installation_id=nullif(current_setting('luminovia.billing_installation',true),'')::uuid
 and v.uploaded_by=nullif(current_setting('luminovia.billing_actor',true),'')::uuid
 and d.id=nullif(current_setting('luminovia.billing_document',true),'')::uuid
 and v.id=nullif(current_setting('luminovia.billing_version',true),'')::uuid
 and l.id=nullif(current_setting('luminovia.billing_lease',true),'')::uuid
 and d.scope='personal' and d.kind=current_setting('luminovia.billing_kind',true)
 and ((d.kind='invoice' and v.mime_type='application/pdf') or (d.kind='expense_receipt' and d.owner_id=v.uploaded_by
 and exists(select from private.expense_receipt_reservations r where r.version_id=v.id and r.owner_id=v.uploaded_by
 and r.expected_sha256=current_setting('luminovia.billing_sha256',true))));
 revoke all on private.billing_worker_scope from public,anon,authenticated,service_role;
 grant select on private.billing_worker_scope to service_role;
 create or replace view private.billing_worker_authorized with (security_barrier=true) as
 select w.* from private.billing_worker_scope w join public.profiles p on p.id=w.actor and p.active
 join public.profiles o on o.id=w.owner_id and o.active
 where (w.kind='expense_receipt' or (
 exists(select from public.user_roles u where u.user_id=o.id and u.role in ('lecturer','senior_lecturer'))
 and (w.actor=w.owner_id or exists(select from public.user_roles u join public.role_permissions r on r.role=u.role
 where u.user_id=w.actor and r.permission='finance.manage'))))
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=w.document_id)
 or (op.kind='account' and op.status<>'completed' and op.target_id in (w.owner_id,w.actor)))
 and not exists(select from public.document_versions v join private.deletion_storage_fences f on f.path=v.object_path
 where v.document_id=w.document_id and f.bucket in ('portal-clean','portal-quarantine'));
 revoke all on private.billing_worker_authorized from public,anon,authenticated,service_role; grant select on private.billing_worker_authorized to service_role;")?;
    let definitions=[
 ("profile","id","public.profiles","exists(select from private.billing_worker_scope w where profiles.id in(w.owner_id,w.actor))","select,update(id)"),
 ("lease","id","private.deletion_upload_leases","id in(select lease_id from private.billing_worker_scope)","select,update(id)"),
 ("document","id,owner_id,current_version_id,status","public.documents",
 "deleted_at is null and exists(select from private.billing_worker_authorized w where w.document_id=documents.id and w.owner_id=documents.owner_id and w.version_id=documents.current_version_id)","select,update(status)"),
 ("version","id,document_id,status,sha256,scanner_version","public.document_versions",
 "exists(select from private.billing_worker_authorized w join public.documents d on d.id=w.document_id and d.current_version_id=w.version_id and d.deleted_at is null
 where w.document_id=document_versions.document_id and w.version_id=document_versions.id
 and (document_versions.status='scanning' or (document_versions.status='clean' and document_versions.sha256=w.digest and document_versions.scanner_version is not null)))",
 "select,update(status,sha256,scanner_version)"),
 ("audit","actor_id,action,resource_id","public.audit_events",
 "action in ('document.format_validated','document.scan_clean') and exists(select from private.billing_worker_authorized w
 join public.documents d on d.id=w.document_id and d.current_version_id=w.version_id and d.status='clean' and d.deleted_at is null
 join public.document_versions v on v.id=w.version_id and v.status='clean' and v.sha256=w.digest and v.scanner_version=w.scanner
 where w.document_id=audit_events.resource_id and w.actor=audit_events.actor_id)","insert")
 ];
    for (name, fields, table, restriction, permissions) in definitions {
        writeln!(
            out,
            "create or replace view private.billing_worker_{name} with (security_barrier=true) as
 select {fields} from {table} where {restriction} with local check option;
 revoke all on private.billing_worker_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.billing_worker_{name} to service_role;"
        )?;
    }
    Ok(())
}
