//! Constrain each reservation to the authorized actor and exact request target.
//! The Rust allocator holds the global, actor and owner locks before quota reads.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "reservation_actor",
        r#"with actor as (
 select a.id,a.operational,a.participant,i.edition='internal' internal,
 coalesce(i.licensed_release=i.installed_release and
 statement_timestamp()>=i.starts_at and statement_timestamp()<i.expires_at,false) licensed,
 current_setting('request.path',true) route,
 exists(select from private.reader_roles where role='client') client,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) teacher,
 null::integer rank, -- Preserve the installed projection layout. Rust owns the ordering.
 exists(select from private.reader_grants where permission='finance.manage') finance,
 exists(select from private.reader_grants where permission='users.manage') users,
 exists(select from private.reader_grants where permission='users.roles.manage') roles,
 exists(select from private.reader_grants where permission='contracts.manage') contracts,
 exists(select from private.reader_grants where permission='organisations.manage') organisations,
 exists(select from private.reader_grants where permission='qualifications.verify') verify,
 exists(select from private.reader_grants where permission='jobs.manage') jobs
 from private.reader_identity a cross join private.reader_installation i
 )
 select * from actor a where
 (a.internal and a.operational and a.route in
 ('/rpc/reserve_document','/rpc/reserve_message_document','/rpc/reserve_organisation_contract'))
 or (a.internal and a.operational and a.teacher and a.route='/rpc/reserve_expense_receipt')
 or (a.internal and (a.operational or a.participant) and a.route='/rpc/reserve_course_chat_document')
 or ((a.internal or a.licensed) and (a.operational or a.participant) and a.route in
 ('/rpc/reserve_learning_portfolio_evidence','/rpc/reserve_course_submission',
 '/rpc/reserve_course_assignment_submission','/rpc/reserve_course_exam_submission'))
 or ((a.internal or a.licensed) and a.operational and a.route in
 ('/rpc/reserve_course_h5p_package','/rpc/reserve_course_scorm_package'))
 or (not a.internal and a.licensed and (a.operational or a.participant) and a.route in
 ('/rpc/reserve_academy_course_material','/rpc/reserve_academy_student_exam_pdf',
 '/rpc/reserve_academy_answer_key_pdf','/rpc/reserve_academy_attendance_pdf','/rpc/reserve_academy_course_chat_file'))"#,
    ),
    Projection::new(
        "reservation_request",
        r#"select a.*,
 nullif(current_setting('luminovia.resv_owner',true),'')::uuid owner_id,
 current_setting('luminovia.resv_scope',true) scope,
 current_setting('luminovia.resv_kind',true) kind,
 nullif(current_setting('luminovia.resv_room',true),'')::uuid room_id,
 nullif(current_setting('luminovia.resv_job',true),'')::uuid job_id,
 nullif(current_setting('luminovia.resv_client',true),'')::uuid client_id,
 nullif(current_setting('luminovia.resv_replace',true),'')::uuid replace_id,
 nullif(current_setting('luminovia.resv_document',true),'')::uuid document_id,
 nullif(current_setting('luminovia.resv_version',true),'')::uuid new_version,
 coalesce(current_setting('luminovia.resv_message_only',true)='true',false) message_only
 from private.reservation_actor a"#,
    ),
    Projection::new(
        "reservation_document_targets",
        r#"select a.replace_id id from private.reservation_request a where a.replace_id is not null
 union select v.document_id from private.reservation_request a
 join public.document_versions v on v.uploaded_by=a.id and v.client_id=a.client_id"#,
    ),
    Projection::new(
        "reservation_room_access",
        r#"with targets as (
 select room_id id from private.reservation_request where room_id is not null
 union select d.room_id from private.reservation_document_targets t join public.documents d using(id) where d.room_id is not null
 )
 select r.id from targets t join public.chat_rooms r using(id) cross join private.reservation_request a
 where a.internal and (
 (a.operational and exists(select from private.reader_task_rooms visible where visible.id=r.id))
 or (a.participant and r.kind='participant_course' and exists(
 select from private.reader_chat_peers peer where peer.room_id=r.id and peer.user_id=a.id)))"#,
    ),
    Projection::new(
        "reservation_document_access",
        r#"select d.id from private.reservation_document_targets target
 join public.documents d using(id)
 cross join private.reservation_request a
 cross join lateral (select exists(select from private.reader_grants where permission='finance.gross.read') gross,
 exists(select from private.reader_grants where permission='contracts.read') contract_read,
 exists(select from private.reader_grants where permission='support.manage') support) permitted
 where a.operational and d.deleted_at is null
 and d.kind not in ('participant_submission','organisation_contract','portfolio_evidence','scorm_package','h5p_package','expense_receipt')
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and case
 when exists(select from private.accounting_customer_credit_notes n where n.document_id=d.id)
 then a.internal and permitted.gross and d.status='clean' and d.kind='invoice'
 when exists(select from private.company_invoice_intakes x where x.document_id=d.id)
 then a.internal and d.status='clean' and exists(
 select from private.company_invoice_intakes x join public.document_versions v on v.id=x.document_version_id and v.document_id=d.id
 where x.document_id=d.id and x.status in ('pending','approved') and v.status='clean' and d.current_version_id=v.id
 and (permitted.gross or (a.jobs and a.organisations and exists(select from private.reader_roles where role='management'))
 or x.organisation_id in(select organisation_id from private.dashboard_memberships)))
 when exists(select from private.accounting_customer_invoices i where i.document_id=d.id)
 then d.status='clean' and d.kind='invoice' and exists(select from private.accounting_customer_invoices i
 where i.document_id=d.id and (permitted.gross or i.organisation_id in(select organisation_id from private.dashboard_memberships)))
 when d.kind='material' and d.scope in ('job_before','job_after')
 and not exists(select from private.reader_visible_jobs j where j.id=d.job_id) then false
 when d.scope='personal' and d.kind='certificate' and d.uploaded_by=a.id and d.owner_id<>a.id
 and a.users and a.verify and a.roles and exists(select from public.profiles p join public.user_roles u on u.user_id=p.id
 where p.id=d.owner_id and p.active and u.role in ('lecturer','senior_lecturer'))
 and (exists(select from private.reader_roles where role='admin')
 or (exists(select from private.reader_roles where role='management')
 and not exists(select from public.user_roles u where u.user_id=d.owner_id and u.role in ('admin','management'))))
 then true
 else (d.scope not in ('job_before','job_after') or a.jobs or a.teacher)
 and (d.scope<>'personal' or d.kind<>'contract' or d.owner_id=a.id or (d.uploaded_by=a.id and a.contracts))
 and (not d.message_only or (d.scope='room' and d.kind='chat'
 and d.room_id in(select id from private.reservation_room_access)
 and (d.owner_id=a.id or exists(select from public.messages m where m.document_id=d.id and m.room_id=d.room_id and m.deleted_at is null))))
 and case
 when exists(select from private.support_attachments x where x.document_id=d.id)
 then exists(select from private.support_attachments x join private.support_tickets t on t.id=x.ticket_id
 where x.document_id=d.id and (permitted.support or (not x.internal and t.requester_id=a.id)))
 when d.scope='room' then d.room_id in(select id from private.reservation_room_access)
 when d.scope='personal' then d.owner_id=a.id or (d.kind='cv' and a.users)
 or (d.kind='contract' and permitted.contract_read) or (d.kind='invoice' and a.finance)
 else a.jobs or exists(select from public.job_claims c where c.job_id=d.job_id and c.lecturer_id=a.id and c.status='confirmed')
 or (d.scope='job_before' and a.teacher and exists(select from public.jobs j where j.id=d.job_id and j.status='published'))
 end end"#,
    ),
    Projection::new(
        "reservation_contract_target",
        r#"select o.id,a.client company_shared
 from private.reservation_actor a join public.organisations o
 on o.id=nullif(current_setting('luminovia.resv_organisation',true),'')::uuid
 where a.route='/rpc/reserve_organisation_contract' and o.archived_at is null
 and case when a.client then exists(select from private.dashboard_memberships m where m.organisation_id=o.id)
 else a.organisations and a.contracts end"#,
    ),
    Projection::new(
        "reservation_scope",
        r#"select a.* from private.reservation_request a
 where a.client_id is not null and a.owner_id is not null and (
 (a.route='/rpc/reserve_document' and not a.message_only
 and a.kind in ('material','chat','cv','certificate','contract','invoice','avatar')
 and (a.kind<>'invoice' or (a.scope='personal'
 and (a.owner_id=a.id or a.finance)
 and exists(select from public.profiles p join public.user_roles u on u.user_id=p.id
 where p.id=a.owner_id and p.active and u.role in ('lecturer','senior_lecturer'))))
 and (a.owner_id=a.id or (
 a.scope='personal' and exists(select from public.profiles p where p.id=a.owner_id and p.active)
 and ((a.kind='contract' and a.contracts) or (a.kind='invoice' and a.finance) or (a.kind='cv' and a.users)
 or (a.kind='certificate' and a.users and a.verify and a.roles
 and exists(select from public.user_roles u where u.user_id=a.owner_id and u.role in ('lecturer','senior_lecturer'))
 and (exists(select from private.reader_roles where role='admin')
 or (exists(select from private.reader_roles where role='management')
 and not exists(select from public.user_roles u where u.user_id=a.owner_id and u.role in ('admin','management'))))))))
 and ((a.scope='personal' and a.room_id is null and a.job_id is null)
 or (a.scope='room' and a.kind='chat' and a.job_id is null and a.room_id in(select id from private.reservation_room_access))
 or (a.scope in ('job_before','job_after') and a.kind='material' and a.room_id is null and a.jobs
 and exists(select from public.jobs j where j.id=a.job_id))))
 or (a.route<>'/rpc/reserve_document' and a.owner_id=a.id and a.replace_id is null and a.job_id is null and (
 (a.scope='personal' and a.room_id is null and not a.message_only and (
 (a.route='/rpc/reserve_organisation_contract' and a.kind='contract' and exists(select from private.reservation_contract_target))
 or (a.route='/rpc/reserve_expense_receipt' and a.kind='expense_receipt')
 or (a.route='/rpc/reserve_learning_portfolio_evidence' and a.kind='portfolio_evidence')
 or (a.route='/rpc/reserve_course_h5p_package' and a.kind='h5p_package')
 or (a.route='/rpc/reserve_course_scorm_package' and a.kind='scorm_package')
 or (a.route in ('/rpc/reserve_course_submission','/rpc/reserve_course_assignment_submission','/rpc/reserve_course_exam_submission')
 and a.kind='participant_submission')
 or (a.route in ('/rpc/reserve_academy_course_material','/rpc/reserve_academy_student_exam_pdf',
 '/rpc/reserve_academy_answer_key_pdf','/rpc/reserve_academy_attendance_pdf') and a.kind='material'
 and exists(select from private.academy_upload_scope x where not x.internal and x.route=a.route and x.room_id is null))
 ))
 or (a.scope='room' and a.kind='chat' and a.message_only and (
 (a.route in ('/rpc/reserve_course_chat_document','/rpc/reserve_message_document') and a.room_id in(select id from private.reservation_room_access)
 and (a.room_id=nullif(current_setting('luminovia.resv_locked_room',true),'')::uuid
 or (a.route='/rpc/reserve_message_document'
 and exists(select from public.chat_rooms r where r.id=a.room_id and r.kind<>'participant_course'))))
 or (a.route='/rpc/reserve_academy_course_chat_file'
 and exists(select from private.academy_upload_scope x where not x.internal and x.route=a.route and x.room_id=a.room_id))
 ))
 )))"#,
    ),
    Projection::new(
        "reservation_room_target",
        r#"select r.kind='participant_course' as participant_course
 from private.reservation_request a join public.chat_rooms r on r.id=a.room_id
 where a.route in ('/rpc/reserve_message_document','/rpc/reserve_course_chat_document')
 and r.id in(select id from private.reservation_room_access)"#,
    ),
    Projection::new(
        "reservation_course_message_replacement",
        r#"select d.id
 from private.reservation_request a join public.documents d on d.id=a.replace_id
 join public.chat_rooms r on r.id=d.room_id and r.kind='participant_course'
 where a.route='/rpc/reserve_document' and d.message_only
 and (d.owner_id=a.id or d.uploaded_by=a.id)"#,
    ),
    Projection::new(
        "reservation_prior",
        r#"select d.id document_id,v.id version_id,v.version,v.object_path,v.status,
 v.original_name,v.mime_type,v.size_bytes,d.owner_id,d.kind,d.scope,d.room_id,d.job_id,d.message_only,
 (exists(select from private.reservation_document_access visible where visible.id=d.id)
 or (d.owner_id=a.id and d.deleted_at is null and not exists(select from private.learning_file_fences f where f.id=d.id)
 and ((a.kind in ('portfolio_evidence','scorm_package','h5p_package','expense_receipt') and d.kind=a.kind)
 or (a.internal and a.participant and d.uploaded_by=a.id and d.current_version_id=v.id and v.version=1
 and d.scope='room' and d.kind='chat' and d.message_only
 and exists(select from public.chat_rooms r join private.reservation_room_access visible using(id)
 where r.id=d.room_id and r.kind='participant_course'))))) accessible
 from private.reservation_scope a join public.document_versions v on v.uploaded_by=a.id and v.client_id=a.client_id
 join public.documents d on d.id=v.document_id"#,
    ),
    Projection::new(
        "reservation_latest",
        r#"select v.version,exists(select from private.organisation_contract_files f
 where f.document_id=v.document_id) contract_bound from private.reservation_scope a
 join public.document_versions v on v.document_id=a.document_id and v.document_id=a.replace_id order by v.version desc limit 1"#,
    ),
    Projection::new(
        "reservation_recent",
        r#"select v.created_at from private.reservation_scope a
 join public.document_versions v on v.uploaded_by=a.id order by v.created_at desc limit 10"#,
    ),
    Projection::new(
        "reservation_stored_sizes",
        r#"select v.size_bytes::bigint size_bytes,(d.owner_id is not null and d.owner_id=a.owner_id) owned
 from private.reservation_scope a cross join public.document_versions v
 left join public.documents d on d.id=v.document_id where a.owner_id is not null"#,
    ),
    Projection::new(
        "reservation_usage",
        r#"select
 null::text owner_used,null::text total_used,
 (select (l.terms #>> '{limits,storage_bytes}')::bigint
 from private.installation_identity i join private.installation_verified_licence l using(installation_id)
 where i.singleton and i.edition<>'internal') licensed_limit
 from private.reservation_scope a"#,
    ),
    Projection::new(
        "reservation_contract_prior",
        r#"select p.version_id,x.organisation_id,x.shared_with_company,x.expected_sha256,
 (d.kind='organisation_contract' and d.current_version_id=p.version_id and d.deleted_at is null
 and not exists(select from private.learning_file_fences f where f.id=p.document_id)) document_ok
 from private.reservation_prior p join private.organisation_contract_files x
 on x.version_id=p.version_id and x.document_id=p.document_id
 join public.documents d on d.id=p.document_id
 where exists(select from private.reservation_scope where route='/rpc/reserve_organisation_contract')"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("reservation_", "exists(select from private.reservation_actor)", &[
        ("write_actor","id","public.profiles",
         "id=auth.uid() and active and exists(select from private.reservation_actor
         where route in ('/rpc/reserve_organisation_contract','/rpc/reserve_learning_portfolio_evidence'))",
         "select,update(id)"),
        ("write_roles","role","public.user_roles",
         "user_id=auth.uid() and exists(select from private.reservation_actor where route='/rpc/reserve_organisation_contract')",
         "select,update(role)"),
        ("write_installation","installation_id","private.installation_identity",
         "singleton and edition<>'internal' and exists(select from private.reservation_actor where route='/rpc/reserve_learning_portfolio_evidence')",
         "select,update(installation_id)"),
        ("upload_roles","user_id,role","public.user_roles",
         "exists(select from private.reservation_scope a where a.route='/rpc/reserve_document' and (
         (a.kind='invoice' and user_roles.user_id=a.owner_id and user_roles.role in ('lecturer','senior_lecturer'))
         or (a.kind='certificate' and a.owner_id<>a.id and user_roles.user_id in (a.id,a.owner_id)
         and user_roles.role in ('lecturer','senior_lecturer','admin','management'))))","select"),
        ("invoice_profiles","id","public.profiles",
         "id in (select a.id from private.reservation_scope a where a.route='/rpc/reserve_document' and a.kind='invoice'
         union select a.owner_id from private.reservation_scope a where a.route='/rpc/reserve_document' and a.kind='invoice') and active",
         "select,update(id)"),
        ("contract_membership","organisation_id","public.client_organisation_memberships",
         "user_id=auth.uid() and removed_at is null and organisation_id in(select id from private.reservation_contract_target where company_shared)",
         "select,update(organisation_id)"),
        ("contract_company","id","public.organisations",
         "id in(select id from private.reservation_contract_target)
         and not exists(select from private.deletion_operations d where d.kind='organisation' and d.target_id=organisations.id)",
         "select,update(id)"),
    ])?;
    c.install("reservation_", "exists(select from private.reservation_scope)", &[
        ("write_limits","singleton,owner_quota_bytes,total_quota_bytes","private.document_storage_limits",
         "singleton","select,update(singleton)"),
        ("replace_row","id,scope,kind,room_id,job_id,uploaded_by","public.documents",
         "exists(select from private.reservation_scope a where a.replace_id=documents.id and a.owner_id=documents.owner_id
         and (documents.owner_id=a.id or documents.uploaded_by=a.id))
         and exists(select from private.reservation_document_access visible where visible.id=documents.id)","select,update(id)"),
        ("write_document","id,owner_id,uploaded_by,scope,kind,room_id,job_id,original_name,mime_type,size_bytes,client_id,message_only,status,current_version_id",
         "public.documents",
         "exists(select from private.reservation_scope a where a.document_id=documents.id and a.owner_id=documents.owner_id
         and a.kind=documents.kind and a.scope=documents.scope and a.room_id is not distinct from documents.room_id
         and a.job_id is not distinct from documents.job_id and
         ((a.replace_id=documents.id and (documents.owner_id=a.id or documents.uploaded_by=a.id))
          or (a.replace_id is null and documents.uploaded_by=a.id and documents.client_id=a.client_id and documents.message_only=a.message_only)))",
         "select,insert(id,owner_id,uploaded_by,scope,kind,room_id,job_id,original_name,mime_type,size_bytes,client_id,message_only),update(status,original_name,mime_type,size_bytes,current_version_id)"),
        ("write_version","id,document_id,version,object_path,original_name,mime_type,size_bytes,uploaded_by,client_id",
         "public.document_versions",
         "exists(select from private.reservation_scope a where a.document_id=document_versions.document_id and a.new_version=document_versions.id
         and a.id=document_versions.uploaded_by and a.client_id=document_versions.client_id
         and exists(select from private.reservation_write_document d where d.id=document_versions.document_id
         and d.mime_type=document_versions.mime_type and d.size_bytes=document_versions.size_bytes)
         and document_versions.object_path=a.id::text||'/'||a.document_id::text||'/'||a.new_version::text)",
         "insert"),
        ("write_audit","actor_id,action,resource_id,details","public.audit_events",
         "actor_id=auth.uid() and action='document.quarantined'
         and resource_id in(select document_id from private.reservation_scope where new_version is not null)",
         "insert"),
        ("contract_delegate_audit","actor_id,action,resource_id,details","public.audit_events",
         "actor_id=auth.uid() and action='document.contract_uploaded_on_behalf'
         and exists(select from private.reservation_scope a where a.route='/rpc/reserve_document' and a.kind='contract'
         and a.document_id=audit_events.resource_id and a.new_version::text=audit_events.details->>'version_id'
         and a.owner_id::text=audit_events.details->>'owner_id' and a.owner_id<>a.id)",
         "insert"),
        ("contract_binding","document_id,version_id,organisation_id,expected_sha256,shared_with_company",
         "private.organisation_contract_files",
         "exists(select from private.reservation_scope a join private.reservation_contract_target o on o.company_shared=a.client
         where a.route='/rpc/reserve_organisation_contract' and a.document_id=organisation_contract_files.document_id
         and a.new_version=organisation_contract_files.version_id and o.id=organisation_contract_files.organisation_id
         and a.client=organisation_contract_files.shared_with_company)",
         "insert"),
        ("contract_document","id,kind","public.documents",
         "kind in ('contract','organisation_contract') and exists(select from private.reservation_scope a
         join private.organisation_contract_files x on x.document_id=a.document_id and x.version_id=a.new_version
         where a.route='/rpc/reserve_organisation_contract' and documents.id=a.document_id
         and documents.current_version_id=a.new_version and documents.owner_id=a.id and documents.uploaded_by=a.id)",
         "select,update(kind)"),
        ("portfolio_binding","version_id,expected_sha256","private.learning_portfolio_uploads",
         "exists(select from private.reservation_scope a join public.document_versions v on v.id=a.new_version
         and v.uploaded_by=a.id and v.client_id=a.client_id join public.documents d on d.id=v.document_id
         where a.route='/rpc/reserve_learning_portfolio_evidence' and v.id=learning_portfolio_uploads.version_id
         and d.owner_id=a.id and d.kind='portfolio_evidence' and d.deleted_at is null
         and not exists(select from private.learning_file_fences f where f.id=d.id))",
         "select,insert"),
    ])
}
