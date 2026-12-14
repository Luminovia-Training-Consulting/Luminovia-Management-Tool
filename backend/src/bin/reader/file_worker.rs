//! Offline provisioning for the dedicated file worker login. The HTTP
//! reader/writer login has no relation to this service-only scope.
use std::io::{self, Write};

pub(super) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login.starts_with(|c: char| c.is_ascii_lowercase())
        || !login
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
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
            "invalid file worker login",
        ));
    }

    writeln!(out,"create or replace view private.file_worker_installation with (security_barrier=true) as
        select i.edition,coalesce(l.terms->>'release_commit'=a.release_commit and l.starts_at<=statement_timestamp()
        and statement_timestamp()<l.expires_at,false) licensed_active,
        coalesce(l.terms->>'release_commit'=a.release_commit and l.starts_at<=statement_timestamp()
        and (statement_timestamp()<l.expires_at or statement_timestamp()<l.grace_until),false) licensed_read,
        i.installation_id,current_setting('luminovia.file_worker_route',true) route,
        l.starts_at licence_starts_at,l.expires_at licence_expires_at,l.grace_until licence_grace_until,
        l.terms->>'release_commit'=a.release_commit release_matches
        from private.installation_identity i left join private.installation_verified_licence l using(installation_id)
        left join private.academy_course_access a using(installation_id)
        where i.singleton and i.installation_id=nullif(current_setting('luminovia.file_worker_installation',true),'')::uuid
        and session_user='{login}'::name and current_user='service_role' and current_setting('role',true)='service_role';
        revoke all on private.file_worker_installation from public,anon,authenticated,service_role;
        grant select on private.file_worker_installation to service_role;")?;

    // The website intake table is optional on dedicated installations. The
    // worker only sees its boolean relationship to the exact wiki attachment.
    writeln!(
        out,
        r#"select to_regclass('private.website_enquiry_attachments') is not null as file_worker_website_registry \gset
\if :file_worker_website_registry
create or replace view private.file_worker_website_attachments with (security_barrier=true) as
select document_id from private.website_enquiry_attachments;
\else
create or replace view private.file_worker_website_attachments with (security_barrier=true) as
select null::uuid as document_id where false;
\endif
revoke all on private.file_worker_website_attachments from public,anon,authenticated,service_role;"#
    )?;
    for (name, query) in READS {
        writeln!(out,"create or replace view private.file_worker_{name} with (security_barrier=true) as {query};
        revoke all on private.file_worker_{name} from public,anon,authenticated,service_role;
        grant select on private.file_worker_{name} to service_role;")?;
    }
    for (name, columns, table, restriction, grants) in WRITES {
        writeln!(
            out,
            "create or replace view private.file_worker_{name} with (security_barrier=true) as
        select {columns} from {table} where exists(select from private.file_worker_installation)
        and ({restriction}) with local check option;
        revoke all on private.file_worker_{name} from public,anon,authenticated,service_role;
        grant {grants} on private.file_worker_{name} to service_role;"
        )?;
    }
    version_guards(
        out,
        "file_worker_scan_version",
        "file_worker_version_guards",
    )
}

/// The source is the worker's existing, lease-bound write view. Expose
/// exactly two facts about that version and no commercial record contents.
pub(super) fn version_guards(out: &mut impl Write, source: &str, name: &str) -> io::Result<()> {
    writeln!(
        out,
        "create or replace view private.{name} with (security_barrier=true) as
        select exists(select from private.organisation_contract_files f
                 where f.document_id=v.document_id and f.retained_at is not null) retained,
               (exists(select from public.contracts c where c.document_version_id=v.id)
                 or exists(select from public.invoices i where i.document_version_id=v.id)) linked
        from private.{source} target join public.document_versions v on v.id=target.id;
        revoke all on private.{name} from public,anon,authenticated,service_role;
        grant select on private.{name} to service_role;"
    )
}

const READS: &[(&str, &str)] = &[
    (
        "request",
        r#"select i.edition,i.licensed_active,i.licensed_read,i.installation_id,i.route,
    nullif(current_setting('luminovia.file_worker_document',true),'')::uuid document_id,
    nullif(current_setting('luminovia.file_worker_version',true),'')::uuid version_id,
    nullif(current_setting('luminovia.file_worker_lease',true),'')::uuid lease_id,
    nullif(current_setting('luminovia.file_worker_actor',true),'')::uuid actor_id,
    nullif(current_setting('luminovia.file_worker_run',true),'')::uuid run_id,
    nullif(current_setting('luminovia.file_worker_round',true),'')::integer round_number,
    nullif(current_setting('luminovia.file_worker_attachment',true),'')::uuid attachment_id,
    current_setting('luminovia.file_worker_kind',true) kind,
    current_setting('luminovia.file_worker_hash',true) digest,
    current_setting('luminovia.file_worker_verdict',true) verdict
    from private.file_worker_installation i"#,
    ),
    (
        "fence_facts",
        r#"select d.id document_id,
        exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
         or (op.status<>'completed' and ((op.kind='account' and op.target_id in(d.owner_id,d.uploaded_by))
         or (op.kind='job' and op.target_id=d.job_id) or (op.kind='chat_room' and op.target_id=d.room_id)))) operation_fence,
        exists(select from public.document_versions v join private.deletion_storage_fences f
         on f.path=v.object_path and f.bucket in ('portal-clean','portal-quarantine') where v.document_id=d.id) storage_fence
        from private.file_worker_request a join public.document_versions v on v.id=a.version_id
        join public.documents d on d.id=v.document_id
        where (a.route in ('deletion_upload_begin','start_document_upload_scan','complete_document_upload','record_document_upload_scan_failure')
         and a.document_id=d.id)
         or a.route in ('learning_file_storage_path','course_submission_storage_path','file_evidence_metadata','record_evidence_download')"#,
    ),
    (
        "origin",
        r#"select a.route,a.verdict,a.lease_id,d.id document_id,v.id version_id,v.uploaded_by uploader_id,d.kind,
    exists(select from private.academy_course_material_intake x where x.version_id=v.id) academy_intake,
    exists(select from private.course_submissions x where x.version_id=v.id) course_submission,
    p.expected_sha256 portfolio_sha,s.expected_sha256 scorm_sha,h.expected_sha256 h5p_sha,
    e.expected_sha256 expense_sha,(s.withdrawn_at is not null or h.withdrawn_at is not null) package_withdrawn
    from private.file_worker_request a join public.document_versions v on v.id=a.version_id and v.document_id=a.document_id
    join public.documents d on d.id=v.document_id
    left join private.learning_portfolio_uploads p on p.version_id=v.id
    left join private.course_scorm_packages s on s.version_id=v.id
    left join private.course_h5p_packages h on h.version_id=v.id
    left join private.expense_receipt_reservations e on e.version_id=v.id
    where a.route in ('start_document_upload_scan','complete_document_upload','record_document_upload_scan_failure')"#,
    ),
    (
        "retained",
        r#"select f.document_id from private.file_worker_origin a
 join private.organisation_contract_files f on f.document_id=a.document_id
 where f.retained_at is not null"#,
    ),
    (
        "audit_profile",
        r#"select p.id from private.file_worker_request a join public.profiles p on p.id=a.actor_id and p.active
    where a.route='record_admin_file_download' and a.document_id is not null"#,
    ),
    (
        "learning_path",
        r#"select d.id document_id,v.object_path,v.scanner_version,a.edition,f.operation_fence,f.storage_fence
    from private.file_worker_request a join public.document_versions v on v.id=a.version_id and v.sha256=a.digest
    and v.status='clean' and v.scanner_version is not null
    join public.documents d on d.id=v.document_id and d.current_version_id=v.id
    and d.status='clean' and d.deleted_at is null and d.scope='personal'
    join private.file_worker_fence_facts f on f.document_id=d.id
    where a.route='learning_file_storage_path' and (a.edition='internal' or a.licensed_read)
    and ((d.kind='portfolio_evidence'
          and exists(select from private.learning_portfolio_uploads x where x.version_id=v.id and x.expected_sha256=a.digest)
          and ((a.kind='portfolio_evidence' and a.run_id is null and a.round_number is null)
           or (a.kind='peer_feedback' and exists(select from private.lms_peer_entries x
               where x.run_id=a.run_id and x.round_number=a.round_number
               and x.attachment_version=v.id and x.user_id=d.owner_id))))
      or (d.kind=a.kind and a.round_number is null and
          ((a.kind='scorm_package' and exists(select from private.course_scorm_packages x where x.version_id=v.id
              and x.run_id=a.run_id and x.expected_sha256=a.digest and x.published_at is not null and x.withdrawn_at is null))
           or (a.kind='h5p_package' and exists(select from private.course_h5p_packages x where x.version_id=v.id
              and x.run_id=a.run_id and x.expected_sha256=a.digest and x.published_at is not null and x.withdrawn_at is null)))))"#,
    ),
    (
        "submission_path",
        r#"select d.id document_id,v.object_path,f.operation_fence,f.storage_fence
    from private.file_worker_request a join private.course_submissions s on s.run_id=a.run_id
    and s.version_id=a.version_id and s.withdrawn_at is null
    join public.document_versions v on v.id=s.version_id and v.status='clean' and v.version=1 and v.sha256=s.expected_sha256
    join public.documents d on d.id=v.document_id and d.current_version_id=v.id and d.kind='participant_submission'
    and d.status='clean' and d.deleted_at is null
    join private.file_worker_fence_facts f on f.document_id=d.id
    where a.route='course_submission_storage_path' and (a.edition='internal' or a.licensed_read)
    and v.object_path=d.owner_id::text||'/'||d.id::text||'/'||v.id::text"#,
    ),
    (
        "evidence",
        r#"select a.actor_id,a.route,a.attachment_id,a.kind,a.version_id,v.document_id,d.owner_id,d.scope,d.kind document_kind,
 v.object_path,v.original_name,v.mime_type,v.size_bytes,v.sha256
 from private.file_worker_request a
 join public.document_versions v on v.id=a.version_id and v.status='clean'
 join public.documents d on d.id=v.document_id and d.deleted_at is null
 join private.file_worker_fence_facts f on f.document_id=d.id and not f.operation_fence and not f.storage_fence
 where a.route in ('file_evidence_metadata','record_evidence_download')
 and (a.edition='internal' or (a.licensed_read and a.kind in ('course','avatar')))
 and not exists(select from private.file_worker_website_attachments w where w.document_id=d.id)
 and (
 (a.kind='avatar' and d.kind='avatar' and d.scope='personal' and d.owner_id=a.attachment_id
  and exists(select from public.profile_avatars x where x.user_id=a.attachment_id and x.document_version_id=v.id))
 or (a.kind='certificate' and d.kind='certificate' and d.scope='personal'
  and exists(select from private.qualification_evidence x where x.id=a.attachment_id and x.document_version_id=v.id
   and x.user_id=d.owner_id and x.withdrawn_at is null and x.sha256=v.sha256))
 or (a.kind='contract' and d.kind='contract' and d.scope='personal' and v.id=a.attachment_id)
 or (a.kind='organisation_contract' and d.kind='organisation_contract' and d.id=a.attachment_id
  and exists(select from private.organisation_contract_files x where x.document_id=d.id and x.version_id=v.id and x.expected_sha256=v.sha256))
 or (a.kind='expense' and v.sha256=a.digest and d.kind='expense_receipt'
  and exists(select from private.expense_receipt_reservations x where x.expense_id=a.attachment_id and x.version_id=v.id and x.expected_sha256=v.sha256))
 or (a.kind='course' and v.sha256=a.digest and (
  exists(select from private.course_teaching_outlines x where x.version_id=v.id)
  or exists(select from private.course_resources x where x.version_id=v.id and x.category='material')
  or exists(select from private.course_exam_documents x where x.version_id=v.id))))"#,
    ),
    (
        "wiki_path",
        r#"select d.id document_id,v.object_path,
    (exists(select from private.support_attachments x where x.document_id=d.id)
     or exists(select from private.file_worker_website_attachments x where x.document_id=d.id)
     or exists(select from private.accounting_customer_invoices x where x.document_id=d.id)
     or exists(select from private.accounting_customer_credit_notes x where x.document_id=d.id)
     or exists(select from private.company_invoice_intakes x where x.document_id=d.id and x.status='pending')) allocated,
    (a.edition<>'internal' and (
      exists(select from private.course_exam_documents x join public.document_versions y on y.id=x.version_id where y.document_id=d.id)
      or exists(select from private.academy_course_material_intake x join public.document_versions y on y.id=x.version_id
       where y.document_id=d.id and x.purpose in ('student_exam','exam_staff','attendance_evidence')))) academy_evidence
    from private.file_worker_request a join private.wiki_revision_attachments w on w.id=a.attachment_id
    and w.version_id=a.version_id
    join public.document_versions v on v.id=w.version_id and v.status='clean' and v.sha256 is not null
    join public.documents d on d.id=v.document_id and d.deleted_at is null and d.status='clean'
    and d.scope='personal' and d.kind='material'
    where a.route='wiki_attachment_storage_path'"#,
    ),
];

const WRITES:&[(&str,&str,&str,&str,&str)]=&[
    ("lock_installation","singleton","private.installation_identity",
     "singleton and edition<>'internal' and exists(select from private.file_worker_installation a
     where a.installation_id=installation_identity.installation_id and a.route='complete_document_upload' and a.licensed_active)",
     "select,update(singleton)"),
    ("begin_document","id","public.documents",
     "exists(select from private.file_worker_request a join public.document_versions v
     on v.id=a.version_id and v.document_id=a.document_id where a.route='deletion_upload_begin' and a.document_id=documents.id)",
     "select,update(id)"),
    ("lease","id,document_id,version_id","private.deletion_upload_leases",
     "exists(select from private.file_worker_request a where
     (a.route='deletion_upload_end' and a.lease_id=deletion_upload_leases.id)
     or (a.route='deletion_upload_begin' and a.document_id=deletion_upload_leases.document_id
     and a.version_id=deletion_upload_leases.version_id)
     or (a.route in ('start_document_upload_scan','complete_document_upload','record_document_upload_scan_failure')
     and a.lease_id=deletion_upload_leases.id and a.document_id=deletion_upload_leases.document_id
     and a.version_id=deletion_upload_leases.version_id))",
     "select,update(id),insert(document_id,version_id),delete"),
    ("profile","id","public.profiles",
     "active and id in(select uploader_id from private.file_worker_origin)","select,update(id)"),
    ("scan_document","id,status","public.documents",
     "deleted_at is null and exists(select from private.file_worker_origin a where a.document_id=documents.id
     and a.version_id=documents.current_version_id and exists(select from private.file_worker_lease))",
     "select,update(status)"),
    ("scan_version","id,status,sha256,scanner_version","public.document_versions",
     "exists(select from private.file_worker_origin a join public.documents d on d.id=a.document_id
     and d.current_version_id=a.version_id and d.deleted_at is null
     where a.version_id=document_versions.id and a.uploader_id=document_versions.uploaded_by
     and not a.academy_intake and not a.course_submission and (a.kind<>'invoice' or a.route<>'complete_document_upload')
     and exists(select from private.file_worker_lease))","select,update(status,sha256,scanner_version)"),
    ("scan_audit","actor_id,action,resource_id","public.audit_events",
     "exists(select from private.file_worker_origin a join public.documents d on d.id=a.document_id
     and d.current_version_id=a.version_id and d.status=a.verdict
     where a.uploader_id=audit_events.actor_id and a.document_id=audit_events.resource_id
     and ((a.verdict='clean' and audit_events.action in ('document.format_validated','document.scan_clean'))
     or (a.verdict='rejected' and audit_events.action='document.scan_rejected'))
     and exists(select from private.file_worker_lease))","insert"),
    ("contract","document_id,version_id,organisation_id,expected_sha256,retained_at,shared_with_company",
     "private.organisation_contract_files",
     "exists(select from private.file_worker_origin a where a.route='complete_document_upload'
     and a.kind='organisation_contract' and a.document_id=organisation_contract_files.document_id
     and a.version_id=organisation_contract_files.version_id)",
     "select,update(retained_at)"),
    ("contract_roles","role","public.user_roles",
     "exists(select from private.file_worker_origin a where a.route='complete_document_upload'
     and a.kind='organisation_contract' and a.uploader_id=user_roles.user_id)","select,update(role)"),
    ("contract_permissions","role,permission","public.role_permissions",
     "permission in ('organisations.manage','contracts.manage') and exists(select from private.file_worker_contract_roles r
     where r.role=role_permissions.role)","select,update(role)"),
    ("contract_membership","user_id","public.client_organisation_memberships",
     "removed_at is null and exists(select from private.file_worker_origin a join private.file_worker_contract b
     on b.document_id=a.document_id and b.version_id=a.version_id where a.uploader_id=client_organisation_memberships.user_id
     and b.shared_with_company and b.organisation_id=client_organisation_memberships.organisation_id)","select,update(user_id)"),
    ("contract_company","id","public.organisations",
     "archived_at is null and exists(select from private.file_worker_contract where organisation_id=organisations.id)
     and not exists(select from private.deletion_operations op where op.target_id=organisations.id and op.kind='organisation')",
     "select,update(id)"),
    ("evidence_audit","actor_id,action,resource_id,details","public.audit_events",
     r#"exists(select from private.file_worker_evidence a join public.profiles p on p.id=a.actor_id and p.active
       where a.route='record_evidence_download' and audit_events.actor_id=a.actor_id
       and audit_events.resource_id=a.attachment_id
       and ((a.kind='expense' and audit_events.action='expense.receipt_downloaded'
         and audit_events.details=jsonb_build_object('version_id',a.version_id))
         or (audit_events.details='{}'::jsonb and (a.kind,audit_events.action) in
          (('certificate','qualification.evidence_downloaded'),('contract','contract.review_downloaded'),
           ('organisation_contract','organisation.contract_downloaded')))))"#,"insert"),
    ("file_audit","actor_id,action,resource_id","public.audit_events",
     r#"action='document.downloaded' and exists(
       select from private.file_worker_request a
       join public.profiles p on p.id=a.actor_id and p.active
       join public.documents d on d.id=a.document_id and d.deleted_at is null
       join public.document_versions v on v.document_id=d.id and v.id=a.version_id and v.status='clean'
       where a.route='record_document_download' and audit_events.actor_id=a.actor_id
       and audit_events.resource_id=d.id and v.sha256 is not distinct from nullif(a.digest,'')
       and not (d.scope in ('personal','job_before','job_after') and d.kind in ('material','invoice','participant_submission')))"#,"insert"),
    ("source_audit","actor_id,action,resource_id,details","public.audit_events",
     r#"action='job.source_downloaded' and exists(
       select from private.file_worker_request a
       join public.profiles p on p.id=a.actor_id and p.active
       join public.jobs j on j.id=a.document_id
       join public.course_runs r on r.id=j.course_run_id
       join public.course_templates t on t.id=r.template_id
       join public.building_block_sources s on s.building_block_id=t.building_block_id and s.id=a.attachment_id
       where a.route='record_job_source_download' and audit_events.actor_id=a.actor_id
       and audit_events.resource_id=j.id and audit_events.details=jsonb_build_object('source_id',s.id)
       and (exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=p.id and c.status='confirmed')
         or exists(select from public.user_roles u join public.role_permissions rp using(role)
                   where u.user_id=p.id and rp.permission='jobs.manage')))"#,"insert"),
    ("admin_audit","actor_id,action,resource_id","private.administration_activity",
     "action='document.file_downloaded' and actor_id in(select id from private.file_worker_audit_profile)
     and resource_id in(select document_id from private.file_worker_request where route='record_admin_file_download')","insert"),
];
