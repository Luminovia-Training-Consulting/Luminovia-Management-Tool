//! Keep imported package metadata, internal notes and commercial terms private to dual managers.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "block_actor",
        r#"select a.id,a.teacher,a.manager and exists(select from private.reader_grants where permission='courses.manage') manager,
 nullif(current_setting('luminovia.block_id',true),'')::uuid target from private.market_actor a"#,
    ),
    Projection::new(
        "block_companies",
        "select id from public.organisations where archived_at is null and (select manager from private.block_actor)",
    ),
    Projection::new(
        "block_originals",
        "select b.job_id,b.course_run_id,b.organisation_id,b.source_key,b.external_id,b.module_key,b.source_version,b.source,b.reviewed,b.provisional from private.training_block_imports b where (select manager from private.block_actor)",
    ),
    Projection::new(
        "block_schedule",
        "select organisation_id,source_key,external_id,source from private.training_block_internal_schedule where (select manager from private.block_actor)",
    ),
    Projection::new(
        "block_native",
        r#"select r.organisation_id,r.id run_id,j.id job_id,t.title,j.title job_title,coalesce(s.starts_at,x.starts_at) starts_at,coalesce(s.ends_at,x.ends_at) ends_at
 from public.course_runs r join public.course_templates t on t.id=r.template_id
 left join public.jobs j on j.course_run_id=r.id left join public.job_sessions s on s.job_id=j.id
 left join public.course_sessions x on x.course_run_id=r.id and j.id is null
 where (select manager from private.block_actor) and (s.id is not null or x.id is not null)
 and not exists(select from private.training_block_imports b where b.course_run_id=r.id)"#,
    ),
    Projection::new(
        "block_offers",
        r#"select b.job_id,nullif(b.reviewed->>'code','') code,b.source->>'department' department,j.status,b.provisional
 from private.training_block_imports b join public.jobs j on j.id=b.job_id join private.reader_visible_jobs v on v.id=j.id
 where j.status in('published','filled') and exists(select from private.block_actor)"#,
    ),
    Projection::new(
        "block_jobs",
        r#"select b.job_id,b.version,j.status,j.title,nullif(b.reviewed->>'code','') code,b.source->>'department' department,
 j.description,j.terms,b.provisional,j.total_amount,j.currency,j.rate_unit,r.response,j.delivery_type,j.location
 from private.training_block_imports b join public.jobs j on j.id=b.job_id cross join private.block_actor a
 left join private.training_block_responses r on r.job_id=j.id and r.lecturer_id=a.id
 where a.manager or (a.teacher and j.id in(select id from private.reader_visible_jobs) and
 (j.status in('published','filled') or exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=a.id and c.status='confirmed')))"#,
    ),
    Projection::new(
        "block_slots",
        r#"select s.id,s.job_id,s.starts_at,s.ends_at from public.job_sessions s
 where s.job_id in(select job_id from private.block_jobs) or s.job_id in(select job_id from private.block_offers)"#,
    ),
    Projection::new(
        "block_internal_links",
        r#"select l.organisation_id,l.source_key,l.external_id,l.sha256,v.document_id,l.document_version_id
 from private.training_block_internal_documents l join public.document_versions v on v.id=l.document_version_id where (select manager from private.block_actor)"#,
    ),
    Projection::new(
        "block_links",
        r#"select l.job_id,l.sha256,v.document_id,l.document_version_id,l.release_to_lecturers,v.original_name name
 from private.training_block_document_links l join public.document_versions v on v.id=l.document_version_id
 join public.documents d on d.id=v.document_id cross join private.block_actor a
 where a.manager or (a.teacher and l.job_id in(select id from private.reader_visible_jobs)
 and l.release_to_lecturers and v.sha256=l.sha256 and d.current_version_id=v.id and v.status='clean' and d.status='clean'
 and d.scope='personal' and d.kind='material' and d.deleted_at is null and exists(select from public.job_claims c where c.job_id=l.job_id and c.lecturer_id=a.id and c.status='confirmed'))"#,
    ),
    Projection::new(
        "block_answers",
        "select x.job_id,x.lecturer_id,p.display_name name,x.response,x.changed_at from private.training_block_responses x join public.profiles p on p.id=x.lecturer_id where (select manager from private.block_actor)",
    ),
    Projection::new(
        "block_eligibility",
        r#"select j.id job_id,j.status,b.authorized_publication,j.claim_deadline,
 (select s.starts_at from public.job_sessions s where s.job_id=j.id order by s.starts_at limit 1) first_start,b.provisional,q.state qualification,
 case when focus.teacher_id=a.id then exists(select from private.reader_unblocked_jobs where id=j.id)
 else not exists(select from private.allocation_restrictions)
 and (exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=focus.teacher_id and c.status='confirmed')
 or ((not (j.company_internal or run.own_lecturers_only) or exists(select from private.company_lecturers cp join public.profiles p on p.id=cp.lecturer_id and p.active
 join public.user_roles u on u.user_id=p.id and u.role in('lecturer','senior_lecturer') where cp.organisation_id=run.organisation_id and cp.lecturer_id=focus.teacher_id))
 and not exists(select from private.job_publication_plans plan where plan.job_id=j.id and plan.state in('active','expired')
 and (plan.audience='selected' or (plan.audience='priority' and statement_timestamp()<plan.selection_ends_at))
 and not exists(select from private.job_publication_invitees v where v.job_id=j.id and v.lecturer_id=focus.teacher_id and v.cancelled_at is null and statement_timestamp()<plan.selection_ends_at))))
 end allowed
 from private.block_actor a join private.training_block_imports b on b.job_id=a.target
 join public.jobs j on j.id=b.job_id join public.course_runs run on run.id=b.course_run_id
 cross join lateral (select case when a.manager and current_setting('request.path',true)='/rpc/confirm_training_block_assignment'
 then (select teacher from private.allocation_scope where offer=j.id) else a.id end teacher_id) focus
 left join private.training_module_qualifications q on q.organisation_id=b.organisation_id and q.module_key=b.module_key and q.lecturer_id=focus.teacher_id
 where focus.teacher_id is not null and (a.manager or (a.teacher and j.id in(select id from private.reader_visible_jobs)))"#,
    ),
    Projection::new(
        "block_prior",
        r#"select b.job_id,j.status,x.authorized_publication,j.claim_deadline,
 exists(select from private.training_block_responses z where z.job_id=x.job_id and z.lecturer_id=a.id and z.response='reserved') reserved,
 (select s.starts_at from public.job_sessions s where s.job_id=j.id order by s.starts_at desc nulls last limit 1) last_start,
 (select s.ends_at from public.job_claims c join public.assignment_sessions s on s.claim_id=c.id where c.lecturer_id=a.id and c.job_id=j.id and c.status='confirmed' and s.released_at is null order by s.ends_at desc nulls last limit 1) last_end
 from private.block_actor a join private.training_block_imports b on b.job_id=a.target
 join private.training_block_imports x on x.organisation_id=b.organisation_id and x.module_key=b.module_key and x.job_id<>b.job_id join public.jobs j on j.id=x.job_id
 where a.teacher and current_setting('request.path',true)='/rpc/respond_to_training_block' and b.job_id in(select id from private.reader_visible_jobs)
 and (exists(select from private.training_block_responses z where z.job_id=j.id and z.lecturer_id=a.id and z.response='reserved')
 or exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=a.id and c.status='confirmed'))"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("block_log_","exists(select from private.block_actor)",&[
 ("events","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((action in('training_block.interested','training_block.reserved') and current_setting('request.path',true)='/rpc/respond_to_training_block' and resource_id in(select job_id from private.block_jobs)) or ((select manager from private.block_actor) and ((action='training_block.internal_documents' and resource_id=(select target from private.block_actor)) or (action in('training_block.imported','training_block.review','training_block.publish','training_block.withdraw','training_block.assignment_confirmed') and resource_id in(select job_id from private.block_originals)))))","insert")
 ])?;
    c.install("block_respond_","current_setting('request.path',true)='/rpc/respond_to_training_block' and (select teacher from private.block_actor)",&[
 ("job","id","public.jobs","id=(select target from private.block_actor) and id in(select id from private.reader_visible_jobs)","select,update(id)"),
 ("answers","job_id,lecturer_id,response,changed_at","private.training_block_responses","lecturer_id=auth.uid() and job_id in(select id from private.block_respond_job) and response in('interested','reserved')","select,insert(job_id,lecturer_id,response),update(response,changed_at)")
 ])?;
    c.install("block_assign_","current_setting('request.path',true)='/rpc/confirm_training_block_assignment' and (select manager from private.block_actor)",&[
 ("job","id,terms_version,lifecycle_version","public.jobs","id=(select target from private.block_actor)","select,update(id)"),
 ("import","job_id,version","private.training_block_imports","job_id=(select target from private.block_actor)","select,update(version)"),
 ("approvals","job_id,lecturer_id,request_id,approved_by,reason","private.training_block_assignment_approvals","job_id=(select target from private.block_actor) and lecturer_id=(select teacher from private.allocation_scope)","select,insert,delete")
 ])?;
    file_commands(c)?;
    import_commands(c)
}
fn file_commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("block_file_","current_setting('request.path',true) in('/rpc/review_training_block','/rpc/bind_training_block_internal_documents') and (select manager from private.block_actor)",&[
 ("docs","id,current_version_id","public.documents","deleted_at is null and scope='personal' and kind='material' and status='clean' and (owner_id=auth.uid() or exists(select from private.block_links l join public.document_versions v on v.id=l.document_version_id and l.sha256=v.sha256 where l.document_version_id=documents.current_version_id) or exists(select from private.block_internal_links l join public.document_versions v on v.id=l.document_version_id and l.sha256=v.sha256 where l.document_version_id=documents.current_version_id))","select,update(id)"),
 ("versions","id,document_id,sha256,size_bytes","public.document_versions","mime_type='application/pdf' and status='clean' and id in(select current_version_id from private.block_file_docs)","select,update(id)")
 ])?;
    c.install("block_bind_","current_setting('request.path',true)='/rpc/bind_training_block_internal_documents' and (select manager from private.block_actor)",&[
 ("plan","organisation_id,source_key,external_id,source","private.training_block_internal_schedule","organisation_id=(select target from private.block_actor)","select,update(external_id)"),
 ("links","organisation_id,source_key,external_id,sha256,document_version_id","private.training_block_internal_documents","organisation_id=(select target from private.block_actor) and document_version_id in(select id from private.block_file_versions)","select,insert,update(document_version_id)")
 ])?;
    c.install("block_edit_","current_setting('request.path',true)='/rpc/review_training_block' and (select manager from private.block_actor)",&[
 ("jobs","id,title,description,terms,amount,total_amount,delivery_type,location,status,lifecycle_version,terms_version,capacity","public.jobs","id=(select target from private.block_actor) and id in(select job_id from private.block_originals)","select,update(capacity,title,description,terms,amount,total_amount,delivery_type,location,terms_version)"),
 ("imports","job_id,reviewed,provisional,version,source,authorized_publication","private.training_block_imports","job_id=(select target from private.block_actor)","select,update(reviewed,provisional,version,authorized_publication)"),
 ("runs","id,template_id,delivery_type,venue","public.course_runs","id in(select course_run_id from private.block_originals where job_id=(select target from private.block_actor))","select,update(delivery_type,venue)"),
 ("templates","id,title,description","public.course_templates","id in(select template_id from private.block_edit_runs)","select,update(title,description)"),
 ("links","job_id,sha256,document_version_id,release_to_lecturers","private.training_block_document_links","job_id=(select target from private.block_actor) and document_version_id in(select id from private.block_file_versions)","select,insert,update(document_version_id,release_to_lecturers)")
 ])
}
fn import_commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("block_load_","current_setting('request.path',true)='/rpc/import_training_blocks' and (select manager from private.block_actor)",&[
 ("company","id","public.organisations","id=(select target from private.block_actor) and archived_at is null","select,update(id)"),
 ("templates","id,title,owner_organisation_id","public.course_templates","owner_organisation_id in(select id from private.block_load_company)","select(id),insert(title,owner_organisation_id)"),
 ("runs","id,template_id,organisation_id,time_zone,creation_origin","public.course_runs","organisation_id in(select id from private.block_load_company) and template_id in(select id from private.block_load_templates) and creation_origin='staff' and time_zone='Europe/Berlin'","select(id),insert(template_id,organisation_id,time_zone,creation_origin)"),
 ("times","id,course_run_id,starts_at,ends_at","public.course_sessions","course_run_id in(select id from private.block_load_runs)","select,insert(course_run_id,starts_at,ends_at)"),
 ("jobs","id,course_run_id,title,description,customer_name,delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,terms,requires_contract,created_by","public.jobs","created_by=auth.uid() and status='draft' and amount=0 and total_amount=0 and requires_contract and course_run_id in(select id from private.block_load_runs)","select(id),insert(course_run_id,title,description,customer_name,delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,terms,requires_contract,created_by)"),
 ("slots","job_id,course_session_id,starts_at,ends_at","public.job_sessions","job_id in(select id from private.block_load_jobs) and course_session_id in(select id from private.block_load_times)","insert"),
 ("imports","job_id,course_run_id,organisation_id,source_key,source_version,external_id,module_key,source,provisional","private.training_block_imports","organisation_id=(select target from private.block_actor) and job_id in(select id from private.block_load_jobs) and course_run_id in(select id from private.block_load_runs)","insert"),
 ("schedule","organisation_id,source_key,external_id,source_version,source","private.training_block_internal_schedule","organisation_id=(select target from private.block_actor)","insert")
 ])
}
