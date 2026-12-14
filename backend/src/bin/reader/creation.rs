//! Data for a draft based on an existing course. The source fingerprint is
//! computed from the same materialized facts that are returned to the editor.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "creation_source",
        r#"select r.id,r.template_id,t.building_block_id,t.building_block_source_id,t.title,t.description,t.syllabus,t.prerequisites,
 r.organisation_id,o.name as customer_name,r.delivery_type,r.venue,r.time_zone,r.own_lecturers_only,
 exists(select from private.company_lecturers l join public.profiles p on p.id=l.lecturer_id and p.active
 join public.user_roles u on u.user_id=p.id and u.role in ('lecturer','senior_lecturer') where l.organisation_id=r.organisation_id) as roster
 from public.course_runs r join public.course_templates t on t.id=r.template_id left join public.organisations o on o.id=r.organisation_id
 where r.archived_at is null and t.archived_at is null and o.archived_at is null and (select manager from private.market_actor)
 and exists(select from private.reader_grants where permission='courses.manage')"#,
    ),
    Projection::new(
        "creation_topics",
        r#"select s.id,t.topic_id from private.creation_source s join public.course_template_topics t on t.template_id=s.template_id"#,
    ),
    Projection::new(
        "creation_times",
        r#"select t.id,t.course_run_id,t.starts_at,t.ends_at from public.course_sessions t join private.creation_source s on s.id=t.course_run_id"#,
    ),
];

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("creator_","(select manager from private.market_actor) and current_setting('request.path',true)='/rpc/training_offer_creator_draft_action'",&[
    ("drafts","id,owner_id,course_run_id,state,revision,payload,job_id,confirmation_hash,updated_at","private.training_offer_creator_drafts","owner_id=auth.uid() and (course_run_id is null or exists(select from private.reader_grants where permission='courses.manage'))","select,insert(id,owner_id,course_run_id,payload),update(state,revision,payload,job_id,confirmation_hash,updated_at)")
    ])?;
    c.install("create_job_","(select manager from private.market_actor) and current_setting('request.path',true) in ('/rpc/training_offer_creator_draft_action','/rpc/create_job','/rpc/create_capacity_job','/rpc/create_commission_job','/rpc/publish_client_request','/rpc/create_course_run_job','/rpc/create_training_offer_from_preset')",&[
 ("companies","id,name,time_zone","public.organisations","archived_at is null","select,insert,update(id)"),
 ("templates","id,title,description,owner_organisation_id","public.course_templates","archived_at is null","select,insert,update(id)"),
 ("runs","id,organisation_id,template_id,time_zone,delivery_type,venue,published,own_lecturers_only,creation_origin","public.course_runs","archived_at is null","select,insert,update(id)"),
 ("courses","id,course_run_id,starts_at,ends_at","public.course_sessions","true","select,insert(course_run_id,starts_at,ends_at),update(id)"),
 ("drafts","id,course_run_id","public.jobs","status='draft'","select"),
 ("jobs","id,course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,claim_deadline,created_by,capacity,capacity_basis,company_internal,terms_version,lifecycle_version","public.jobs","created_by=auth.uid() and status in ('draft','published')","select,insert,update(capacity,status,lifecycle_version)"),
 ("sessions","job_id,course_session_id,starts_at,ends_at","public.job_sessions","job_id in(select id from private.create_job_jobs)","insert"),
 ("requirements","job_id,topic_id","public.job_requirements","job_id in(select id from private.create_job_jobs)","insert"),
 ("topics","template_id,topic_id","public.course_template_topics","true","insert"),
 ("known","id","public.topics","true","select"),
 ("roster","organisation_id,lecturer_id","private.company_lecturers","exists(select from public.profiles p join public.user_roles r on r.user_id=p.id where p.active and p.id=company_lecturers.lecturer_id and r.role in ('lecturer','senior_lecturer'))","select"),
 ("requests","id,requested_by,client_id,organisation_id,payload,job_id,status,created_at,published_platform_percent,creation_options,publication_options","private.client_course_requests","requested_by=auth.uid()","select,insert,update(job_id,status,published_platform_percent,publication_options)"),
 ("links","actor_id,client_id,course_run_id,parameters,job_id","private.course_run_job_requests","actor_id=auth.uid()","select,insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('client.request_submitted','client.request_published','course.run_offer_created','job.created.draft','job.created.published','job.capacity_created')","insert")
 ])?;
    c.install("create_job_","(select manager from private.market_actor) and (select gross from private.pricing_capabilities) and current_setting('request.path',true) in ('/rpc/create_training_offer_from_preset','/rpc/training_offer_creator_draft_action')",&[
 ("presets","id,organisation_id,currency,revision,configuration","private.training_commercial_presets","archived_at is null","select,update(id)"),
 ("sources","job_id,training_creation_preset","private.job_commission_offers","job_id in(select id from private.create_job_jobs)","select,update(training_creation_preset)")
 ])
}
