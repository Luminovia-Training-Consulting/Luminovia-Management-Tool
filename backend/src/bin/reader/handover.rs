use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "handover_contract_access",
        r#"select nullif(current_setting('luminovia.handover_org',true),'')::uuid id,p.client
 from private.framework_permissions p where current_setting('request.path',true)='/rpc/organisation_contract_download'
 and ((p.client and exists(select from private.dashboard_memberships m
 where m.organisation_id=nullif(current_setting('luminovia.handover_org',true),'')::uuid))
 or (not p.client and p.manage))"#,
    ),
    Projection::new(
        "handover_download",
        r#"select d.id,v.id version_id,v.sha256,d.original_name
 from private.handover_contract_access a join private.organisation_contract_files f on f.organisation_id=a.id
 join public.documents d on d.id=f.document_id and d.current_version_id=f.version_id
 join public.document_versions v on v.id=f.version_id and v.document_id=d.id
 where d.id=nullif(current_setting('luminovia.handover_doc',true),'')::uuid and (not a.client or f.shared_with_company)
 and f.retained_at is not null and d.kind='organisation_contract' and d.deleted_at is null
 and d.status='clean' and v.status='clean' and v.mime_type='application/pdf' and v.version=1 and v.sha256=f.expected_sha256
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
 or (op.status<>'completed' and op.target_id in(d.owner_id,d.uploaded_by,d.job_id,d.room_id,f.organisation_id,d.current_version_id)))
 and not exists(select from private.deletion_storage_fences fence where fence.path=v.object_path
 and fence.bucket in ('portal-clean','portal-quarantine'))"#,
    ),
];
// Optional, only after deletion_review::install for its isolated login. No
// data or mutation permissions are granted to the ordinary command role.
pub(super) fn install(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        || matches!(
            login,
            "authenticated" | "anon" | "service_role" | "public" | "authenticator" | "postgres"
        )
    {
        return Err(std::io::Error::other("invalid handover login"));
    }
    writeln!(
        out,
        r#"
select (case when exists(select from pg_catalog.pg_roles r where r.rolname='{login}' and r.rolcanlogin and r.rolbypassrls
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_catalog.pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 then '{login}' else '' end)::regrole;
 grant select,update(id) on public.organisation_contacts to "{login}";
 grant select on private.course_workspace_settings,private.company_dispatch_settings to "{login}";
 create or replace view private.handover_owned_plan with(security_barrier=true) as
 select id,expires_at,target_id from private.deletion_plans where actor_id=auth.uid() and kind='organisation_contact'
 and id=nullif(current_setting('luminovia.handover_plan',true),'')::uuid
 and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role
 where u.user_id=auth.uid() and (r.permission='organisations.manage' or (u.role in ('owner','admin') and r.permission='users.manage')))
 and session_user='{login}'::name and current_setting('request.path',true)='/rpc/reassign_organisation_contact';
 revoke all on private.handover_owned_plan from public,anon,authenticated,service_role;
 grant select,delete on private.handover_owned_plan to "{login}";
 create or replace view private.handover_workspace with(security_barrier=true) as
 select contact_id,version from private.course_workspace_settings
 where contact_id in (select target_id from private.handover_owned_plan where expires_at>clock_timestamp());
 create or replace view private.handover_dispatch with(security_barrier=true) as
 select contact_id from private.company_dispatch_settings
 where contact_id in (select target_id from private.handover_owned_plan where expires_at>clock_timestamp());
 revoke all on private.handover_workspace,private.handover_dispatch from public,anon,authenticated,service_role;
 grant select,update(contact_id,version) on private.handover_workspace to "{login}";
 grant select,update(contact_id) on private.handover_dispatch to "{login}";

 select format('grant select on %s to %I',rel,'{login}'),
 format('create or replace view private.%I with (security_barrier=true) as select distinct 1 as guard from %s where false',gate,rel),
 format('revoke all on private.%I from public,anon,authenticated,service_role',gate),
 format('grant update on private.%I to %I',gate,'{login}')
 from (
 select distinct rel,'deletion_lock_'||rel::oid::text gate from (
 select c.conrelid::regclass rel from pg_catalog.pg_constraint c where c.contype='f'
 and c.confrelid='public.organisation_contacts'::regclass and c.connamespace in ('public'::regnamespace,'private'::regnamespace)
 union select 'private.company_dispatch_settings'::regclass
 union select 'private.course_workspace_settings'::regclass) refs
 ) dependencies order by rel::oid
 \gexec"#
    )
}
