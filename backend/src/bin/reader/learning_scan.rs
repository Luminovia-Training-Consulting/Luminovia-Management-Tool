use super::Projection;
#[path = "learning_scan/service.rs"]
mod service;
pub(super) use service::service_views;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "scan_portfolio",
        r#"select d.id,d.scope,d.kind,d.owner_id,d.uploaded_by,d.room_id,d.job_id,d.original_name,d.mime_type,d.size_bytes,d.status,d.current_version_id,d.created_at,x.expected_sha256
 from private.reader_installation i cross join private.reader_identity a join public.documents d on d.owner_id=a.id
 join public.document_versions v on v.document_id=d.id and v.id=d.current_version_id and v.uploaded_by=a.id
 join private.learning_portfolio_uploads x on x.version_id=v.id
 where current_setting('request.path',true)='/rpc/learning_portfolio_evidence_upload_status'
 and (a.operational or a.participant) and (i.edition='internal' or (i.licensed_release=i.installed_release and i.starts_at<=statement_timestamp() and statement_timestamp()<i.expires_at))
 and d.id::text=current_setting('luminovia.scan_doc',true) and v.id::text=current_setting('luminovia.scan_version',true)
 and d.kind='portfolio_evidence' and d.deleted_at is null and not exists(select from private.learning_file_fences f where f.id=d.id)
 and (d.status<>'clean' or (v.status='clean' and v.sha256=x.expected_sha256 and v.scanner_version is not null))"#,
    ),
    Projection::new(
        "scan_company",
        r#"select x.* from (
 select nullif(current_setting('luminovia.scan_company',true),'')::uuid organisation_id,exists(select from private.reader_roles where role='client') client
 from private.reader_identity a cross join private.reader_installation i where a.operational and i.edition='internal'
 and current_setting('request.path',true)='/rpc/organisation_contract_upload_status') x
 where case when x.client then exists(select from private.dashboard_memberships m where m.organisation_id=x.organisation_id)
 else exists(select from private.reader_grants where permission='organisations.manage') and exists(select from private.reader_grants where permission='contracts.manage') end"#,
    ),
    Projection::new(
        "scan_contract",
        r#"select to_jsonb(d) document,v.status,v.scanner_version,v.sha256
 from private.scan_company a join private.organisation_contract_files f using(organisation_id)
 join public.organisations o on o.id=f.organisation_id join public.documents d on d.id=f.document_id and d.current_version_id=f.version_id
 join public.document_versions v on v.id=f.version_id and v.document_id=d.id
 where d.id::text=current_setting('luminovia.scan_doc',true) and v.id::text=current_setting('luminovia.scan_version',true)
 and (not a.client or (f.shared_with_company and v.uploaded_by=auth.uid()))
 and d.kind='organisation_contract' and d.deleted_at is null and not exists(select from private.learning_file_fences x where x.id=d.id)
 and ((d.status<>'clean' and o.archived_at is null) or (f.retained_at is not null and d.status='clean' and v.status='clean' and v.mime_type='application/pdf'
 and v.version=1 and v.sha256=f.expected_sha256 and (v.scanner_version like 'ClamAV %' or v.scanner_version='Luminovia file format validation v1')))"#,
    ),
];
