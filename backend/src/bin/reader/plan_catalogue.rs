use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "plan_cat_actor",
        r#"select auth.uid() actor,
 exists(select from private.reader_grants where permission='jobs.manage') jobs,
 exists(select from private.reader_grants where permission='courses.manage') courses,
 exists(select from private.reader_grants where permission='organisations.manage') companies,
 exists(select from private.reader_roles where role in ('admin','management')) management,
 nullif(current_setting('luminovia.plan_company',true),'')::uuid company,
 nullif(current_setting('luminovia.plan_job',true),'')::uuid job,
 nullif(current_setting('luminovia.plan_key',true),'')::uuid request_id
 from private.reader_installation where edition='internal' and current_setting('request.path',true)='/rpc/platform_json_plan'
 and exists(select from private.reader_roles where role in ('owner','admin','management'))"#,
    ),
    Projection::new(
        "plan_cat_job",
        r#"select j.id,j.status,j.delivery_type,j.lifecycle_version,j.terms_version,
 exists(select from private.job_commission_offers o where o.job_id=j.id and o.pricing_mode='role_split') commissioned
 from public.jobs j join private.plan_cat_actor a on a.jobs and j.id=a.job and exists(select from private.reader_job_owners x where x.job_id=j.id and x.organisation_id=a.company)"#,
    ),
    Projection::new(
        "plan_cat_busy",
        r#"select j.course_run_id from public.jobs j join private.plan_cat_actor a on a.jobs and a.courses
 where j.course_run_id=nullif(current_setting('luminovia.plan_run',true),'')::uuid and j.status in ('draft','published','filled')"#,
    ),
    Projection::new(
        "plan_cat_quote",
        r#"select p.id,coalesce(l.version,1)::int version,
 exists(select from public.user_roles u where u.user_id=p.id and u.role='senior_lecturer') senior,
 exists(select from private.company_lecturer_blocks b where b.organisation_id=a.company and b.lecturer_id=p.id and b.blocked) blocked
 from public.profiles p join private.plan_cat_actor a on a.jobs and a.courses
 left join private.lecturer_compensation l on l.user_id=p.id
 where p.id=nullif(current_setting('luminovia.plan_lecturer',true),'')::uuid and p.active"#,
    ),
    Projection::new(
        "plan_cat_previous",
        r#"select r.request_digest,r.job_id,
 (r.template_id is null or exists(select from public.course_templates t where t.id=r.template_id))
 and (r.course_run_id is null or exists(select from public.course_runs c where c.id=r.course_run_id))
 and (r.job_id is null or exists(select from public.jobs j where j.id=r.job_id)) available,
 r.template_id,r.course_run_id,r.published,
 exists(select from public.course_templates t where t.id=r.template_id) template_present,
 exists(select from public.course_runs c where c.id=r.course_run_id) run_present,
 exists(select from public.jobs j where j.id=r.job_id) job_present
 from private.course_json_import_receipts r join private.plan_cat_actor a on a.actor=r.actor_id and a.request_id=r.request_id
 where a.management and a.courses and (r.job_id is null or a.jobs)"#,
    ),
    Projection::new(
        "plan_cat_assigned",
        r#"select j.id,j.course_run_id,c.lecturer_id,p.display_name
 from public.job_claims c join public.jobs j on j.id=c.job_id
 join public.profiles p on p.id=c.lecturer_id
 join private.reader_job_owners o on o.job_id=j.id
 join private.plan_cat_actor a on a.company=o.organisation_id and a.management and a.jobs and a.courses
 where c.status='confirmed' and a.request_id is not null"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("plan_cat_","exists(select from private.plan_cat_actor)",&[


 ("account","id","public.profiles","active and id=auth.uid()","select,update(id)"),
 ("roles","role,user_id","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("company","id,name","public.organisations","archived_at is null and id=(select company from private.plan_cat_actor where courses)","select,update(id)"),
 ("templates","id,title,description","public.course_templates","archived_at is null and (select courses from private.plan_cat_actor)","select,update(id)"),
 ("runs","id,template_id,delivery_type,venue,time_zone,published","public.course_runs","archived_at is null and exists(select from private.plan_cat_actor a where a.courses and (a.jobs or a.management) and course_runs.organisation_id is not distinct from a.company) and id=nullif(current_setting('luminovia.plan_run',true),'')::uuid","select,update(id,published)"),
 ("sessions","id,course_run_id,starts_at,ends_at","public.course_sessions","course_run_id in(select id from private.plan_cat_runs)","select"),
 ("staffing","transaction_id,course_run_id,lecturer_id","private.course_json_staffing_context","transaction_id=pg_current_xact_id_if_assigned() and course_run_id in(select id from private.plan_cat_runs) and lecturer_id in(select id from private.plan_cat_quote)","select,insert,delete"),
 ("topics","id,kind,label_de,label_en","public.topics","archived_at is null and (select courses and (jobs or management) from private.plan_cat_actor)","select,update(id)"),
 ("lecturers","id,display_name","public.profiles","active and exists(select from public.user_roles r where r.user_id=profiles.id and r.role in ('lecturer','senior_lecturer')) and (select courses and jobs from private.plan_cat_actor)","select,update(id)"),
 ("receipts","actor_id,request_id,request_digest,template_id,course_run_id,job_id,published","private.course_json_import_receipts",
 r#"actor_id=auth.uid() and request_id=(select request_id from private.plan_cat_actor where courses and jobs and management)
 and job_id in(select id from private.plan_cat_job)
 and (template_id is null or exists(select from public.course_templates t where t.id=course_json_import_receipts.template_id and t.owner_organisation_id=(select company from private.plan_cat_actor)))
 and (course_run_id is null or exists(select from public.course_runs r where r.id=course_json_import_receipts.course_run_id and r.organisation_id=(select company from private.plan_cat_actor)))"#,"insert"),
 ("draft_receipts","actor_id,request_id,request_digest,template_id,course_run_id,job_id,published","private.course_json_import_receipts",
 r#"actor_id=auth.uid() and job_id is null and published is false
 and exists(select from private.plan_cat_actor a join public.course_templates t
 on t.id=course_json_import_receipts.template_id and t.owner_organisation_id is not distinct from a.company
 where a.courses and a.management and a.request_id=course_json_import_receipts.request_id
 and (course_json_import_receipts.course_run_id is null or exists(select from public.course_runs r
 where r.id=course_json_import_receipts.course_run_id and r.template_id=t.id
 and r.organisation_id is not distinct from a.company and not r.published)))"#,"insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.json.imported' and resource_id in(select coalesce(job_id,course_run_id,template_id) from private.plan_cat_previous where available)","insert")
 ])?;
    files(c)?;
    recorded(c)
}
fn files(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("plan_cat_","exists(select from private.plan_cat_actor where management and courses and request_id is not null)",&[
 ("uploads","id,current_version_id,scope,job_id,client_id,uploaded_by","public.documents",
 "owner_id=auth.uid() and status='clean' and kind='material' and deleted_at is null and ((scope='personal' and job_id is null) or (scope in ('job_before','job_after') and job_id in(select id from private.plan_cat_job)))","select,update(scope,job_id)"),
 ("versions","id,document_id,client_id,original_name,mime_type,sha256,size_bytes,version","public.document_versions",
 "uploaded_by=auth.uid() and exists(select from private.portable_clean_files f where f.version_id=document_versions.id and f.current_version_id=document_versions.id and f.scope='personal')","select,update(id)"),
 ("staged","id","public.document_versions","uploaded_by=auth.uid() and version=1 and not exists(select from public.document_versions other where other.document_id=document_versions.document_id and other.id<>document_versions.id) and not exists(select from private.course_resources r where r.version_id=document_versions.id)","select"),
 ("resources","id,run_id,version_id,audience,category,created_by,ownership_kind","private.course_resources",
 r#"created_by=auth.uid() and ownership_kind='staff' and version_id in(select id from private.plan_cat_versions) and run_id in(select id from private.plan_cat_runs)
 and (category='material' or exists(select from private.company_premium_settings where enabled and activation and organisation_id=(select company from private.plan_cat_actor)))"#,
 "select,insert(run_id,version_id,audience,category,created_by,ownership_kind)"),
 ("files_audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.resource_share' and resource_id in(select id from private.plan_cat_resources)","insert")
 ])
}
fn recorded(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("plan_cat_","exists(select from private.plan_cat_actor where management and jobs and courses)",&[
 ("roster","lecturer_id","private.company_lecturers","organisation_id=(select company from private.plan_cat_actor) and lecturer_id in(select id from private.plan_cat_quote)","select"),
 ("contracts","id,user_id,version,parent_contract_id,effective_from,expires_at,revoked_at,status","public.contracts","user_id in(select id from private.plan_cat_quote)","select"),
 ("exempt","lecturer_id","private.lecturer_takeover_exemptions","lecturer_id in(select id from private.plan_cat_quote)","select"),
 ("cv","owner_id","public.documents","owner_id in(select id from private.plan_cat_quote) and kind='cv' and scope='personal' and status='clean' and deleted_at is null and exists(select from public.document_versions v where v.id=documents.current_version_id and v.document_id=documents.id and v.status='clean')","select"),
 ("events","starts_at,ends_at","public.personal_events","user_id in(select id from private.plan_cat_quote)","select"),
 ("records","id,course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,terms_version,requires_contract,created_by,company_internal","public.jobs",
 "course_run_id in(select id from private.plan_cat_runs) and created_by=auth.uid() and status='filled' and company_internal and amount=0 and total_amount=0 and currency='EUR' and rate_unit='fixed_total' and not requires_contract",
 "select,insert(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,company_internal)"),
 ("slots","job_id,course_session_id,starts_at,ends_at","public.job_sessions","job_id in(select id from private.plan_cat_records where id=(select job from private.plan_cat_actor)) and course_session_id in(select id from private.plan_cat_sessions)","select,insert"),
 ("requirements","job_id,topic_id","public.job_requirements","job_id in(select id from private.plan_cat_records where id=(select job from private.plan_cat_actor)) and topic_id in(select id from private.plan_cat_topics)","insert"),
 ("claims","id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version","public.job_claims","job_id in(select id from private.plan_cat_records where id=(select job from private.plan_cat_actor)) and lecturer_id in(select id from private.plan_cat_quote) and amount=0 and total_amount=0 and currency='EUR' and rate_unit='fixed_total'","select,insert(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)"),
 ("assignments","claim_id,lecturer_id,starts_at,ends_at","public.assignment_sessions","claim_id in(select id from private.plan_cat_claims) and lecturer_id in(select id from private.plan_cat_quote)","insert"),
 ("record_audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.json.staffing_recorded' and resource_id in(select id from private.plan_cat_claims)","insert")
 ])
}
