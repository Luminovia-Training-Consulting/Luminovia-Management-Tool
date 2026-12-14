//! Shared request briefs. Restrict exact document versions to own material
//! or versions already shared with the selected authorised request.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "request_customers",
        r#"select o.id,a.gross,a.id actor,m.organisation_id is not null member
 from public.organisations o cross join private.analytics_actor a left join private.dashboard_memberships m on m.organisation_id=o.id
 where o.archived_at is null and (a.gross or m.organisation_id is not null
 or (current_setting('request.path',true)='/rpc/publish_client_request' and (select price_own from private.pricing_capabilities)
 and exists(select from private.client_course_requests q where q.organisation_id=o.id and q.requested_by=auth.uid()
 and q.id=nullif(current_setting('luminovia.request_id',true),'')::uuid)))"#,
    ),
    Projection::new(
        "request_selection",
        r#"select r.id,r.organisation_id,r.status,r.job_id,r.payload,r.portable_offer,b.version,b.content,a.member,a.gross
 from private.client_course_requests r join private.request_customers a on a.id=r.organisation_id
 left join private.client_request_briefs b on b.request_id=r.id
 where r.id=nullif(current_setting('luminovia.request_id',true),'')::uuid"#,
    ),
    Projection::new(
        "request_history",
        r#"select h.id,h.event,h.snapshot,h.created_at from private.client_request_revisions h
 join private.request_selection r on r.id=h.request_id"#,
    ),
    Projection::new(
        "request_materials",
        r#"select v.id,v.original_name,v.sha256,d.scope,d.owner_id=auth.uid() mine
 from public.document_versions v join public.documents d on d.id=v.document_id cross join private.request_selection r
 where d.deleted_at is null and d.kind='material' and v.status='clean'
 and ((d.scope='personal' and d.owner_id=auth.uid()) or exists(select from jsonb_array_elements(r.content->'documents') ref where ref->>'version_id'=v.id::text))
 and not exists(select from private.deletion_operations op where op.kind='document' and op.target_id=d.id)
 and not exists(select from private.deletion_storage_fences f where f.path=v.object_path and f.bucket in ('portal-clean','portal-quarantine'))"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("request_write_","current_setting('request.path',true) in ('/rpc/company_import_course_json','/rpc/company_import_course_json_batch_item','/rpc/cancel_client_request','/rpc/save_client_request_brief','/rpc/create_client_request','/rpc/create_client_request_with_brief','/rpc/repeat_client_request','/rpc/publish_client_request')",&[
 ("publication","id,job_id,status,creation_options,publication_options,published_platform_percent,requested_by,organisation_id","private.client_course_requests","current_setting('request.path',true)='/rpc/publish_client_request' and id in(select id from private.request_selection) and ((select gross from private.pricing_capabilities) or (requested_by=auth.uid() and (select price_own from private.pricing_capabilities)))","select,update(status,job_id,publication_options,published_platform_percent)"),
 ("posted","id,terms,requires_contract,claim_deadline","public.jobs","id in(select job_id from private.request_write_publication)","select"),
 ("commissions","job_id,pricing_mode","private.job_commission_offers","job_id in(select job_id from private.request_write_publication)","select"),
 ("submissions","id,organisation_id,requested_by,client_id,payload,created_at","private.client_course_requests","requested_by=auth.uid() and organisation_id in(select id from private.request_customers)","select,insert(organisation_id,requested_by,client_id,payload)"),
 ("recent","id,client_id,created_at","private.client_course_requests","requested_by=auth.uid()","select"),
 ("companies","id","public.organisations","archived_at is null and id in(select id from private.request_customers)","select,update(id)"),
 ("topics","id","public.topics","true","select"),
 ("roster","organisation_id","private.company_lecturers","organisation_id in(select id from private.request_customers) and exists(select from public.profiles p join public.user_roles u on u.user_id=p.id and u.role in ('lecturer','senior_lecturer') where p.id=company_lecturers.lecturer_id and p.active)","select"),
 ("slots","ends_at","public.job_sessions","job_id in(select job_id from private.request_selection where member)","select"),
 ("requests","id,status,job_id","private.client_course_requests","id=nullif(current_setting('luminovia.request_id',true),'')::uuid and organisation_id in(select id from private.request_customers)","select,update(status)"),
 ("briefs","request_id,content,version,updated_at","private.client_request_briefs","request_id in(select id from private.request_selection where status='submitted' and job_id is null)","select,insert,update(content,version,updated_at)"),
 ("history","request_id,actor_id,event,snapshot","private.client_request_revisions","request_id in(select id from private.request_selection) and actor_id=auth.uid() and event in ('brief_saved','cancelled','published')","insert"),
 ("audit","resource_id,actor_id,action","public.audit_events","resource_id in(select id from private.request_selection) and actor_id=auth.uid() and action in ('client.request_cancelled','client.request_submitted','client.request_published')","insert")
 ])
}
