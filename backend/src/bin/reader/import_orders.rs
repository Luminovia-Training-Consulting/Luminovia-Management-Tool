//! Company course imports are scoped to one current client membership.
//! The actor may retry a receipt only while each destination still belongs to it.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "order_import_scope",
        r#"select m.organisation_id,auth.uid() actor,
 nullif(current_setting('luminovia.order_import_key',true),'')::uuid request_id
 from private.dashboard_memberships m cross join private.reader_installation i
 where i.edition='internal' and exists(select from private.reader_identity where operational)
 and exists(select from private.reader_roles where role='client')
 and m.organisation_id=nullif(current_setting('luminovia.order_import_org',true),'')::uuid
 and current_setting('request.path',true) in ('/rpc/company_import_course_json','/rpc/company_import_course_json_batch_item')"#,
    ),
    Projection::new(
        "order_import_replay",
        r#"select r.request_digest,r.company_organisation_id=s.organisation_id same_company,
 t.id template_id,c.id course_run_id,q.id client_request_id,
 (r.template_id is null or t.id is not null) and (r.course_run_id is null or c.id is not null)
 and (r.client_request_id is null or q.id is not null) available
 from private.order_import_scope s join private.course_json_import_receipts r on r.actor_id=s.actor and r.request_id=s.request_id
 left join public.course_templates t on t.id=r.template_id and t.owner_organisation_id=s.organisation_id
 left join public.course_runs c on c.id=r.course_run_id and c.organisation_id=s.organisation_id
 left join private.client_course_requests q on q.id=r.client_request_id and q.organisation_id=s.organisation_id"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("order_import_","exists(select from private.order_import_scope)",&[
("account","id","public.profiles","id=auth.uid() and active","select,update(id)"),
("role","user_id","public.user_roles","user_id=auth.uid() and role='client'","select,update(user_id)"),
("company","id","public.organisations","id=(select organisation_id from private.order_import_scope) and archived_at is null","select,update(id)"),
("membership","organisation_id","public.client_organisation_memberships","organisation_id=(select organisation_id from private.order_import_scope) and user_id=auth.uid() and removed_at is null","select,update(organisation_id)"),
("topics","id,kind,label_de,label_en","public.topics","archived_at is null","select,update(id)"),
("offer","id,portable_offer","private.client_course_requests","organisation_id=(select organisation_id from private.order_import_scope) and requested_by=auth.uid() and status='submitted' and job_id is null and id=nullif(current_setting('luminovia.request_id',true),'')::uuid","select,update(portable_offer)"),
("receipt","actor_id,request_id,request_digest,company_organisation_id,template_id,course_run_id,client_request_id,published","private.course_json_import_receipts",r#"actor_id=auth.uid() and not published and request_id=(select request_id from private.order_import_scope)
 and company_organisation_id=(select organisation_id from private.order_import_scope)
 and (template_id is null or exists(select from public.course_templates t where t.id=course_json_import_receipts.template_id and t.owner_organisation_id=company_organisation_id))
 and (course_run_id is null or exists(select from public.course_runs r where r.id=course_json_import_receipts.course_run_id and r.organisation_id=company_organisation_id))
 and (client_request_id is null or exists(select from private.client_course_requests q where q.id=course_json_import_receipts.client_request_id and q.organisation_id=company_organisation_id and q.requested_by=auth.uid()))"#,"insert"),
("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.json.company_imported' and exists(select from private.order_import_replay r where r.same_company and r.available and resource_id in (r.template_id,r.course_run_id,r.client_request_id))","insert")
])
}
