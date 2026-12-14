use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "calendar_actor",
        r#"select a.id,a.manager,a.internal,a.internal or coalesce(i.expires_at>statement_timestamp(),false) active,
 exists(select from private.reader_grants where permission='jobs.manage') and exists(select from private.reader_grants where permission='finance.gross.read') offers
 from private.creator_actor a cross join private.reader_installation i
 where current_setting('request.path',true) in ('/rpc/course_series_for_run','/rpc/plan_course_series','/rpc/revise_course_series','/rpc/copy_training_course')
 and (a.internal or a.manager and i.starts_at<=statement_timestamp() and i.licensed_release=i.installed_release and (i.expires_at>statement_timestamp() or i.grace_until>statement_timestamp()))"#,
    ),
    Projection::new(
        "calendar_runs",
        r#"select r.id,r.organisation_id,r.time_zone from public.course_runs r cross join private.calendar_actor a
 where (a.manager and r.organisation_id is null) or (exists(select from public.organisations o where o.id=r.organisation_id and o.archived_at is null)
 and (a.manager or exists(select from private.dashboard_memberships m where m.organisation_id=r.organisation_id)))"#,
    ),
    Projection::new(
        "calendar_receipt",
        r#"select q.actor_id,q.request_id,q.organisation_id,q.time_zone,q.patterns,q.run_ids from private.course_series_requests q
 join private.calendar_runs r on q.run_ids @> array[r.id] where r.id::text=current_setting('luminovia.series_anchor',true)"#,
    ),
    Projection::new(
        "calendar_details",
        r#"select r.id,r.organisation_id,r.time_zone,r.published,r.archived_at is not null archived,
 exists(select from public.jobs j where j.course_run_id=r.id) allocated,exists(select from public.course_enrolments e where e.course_run_id=r.id) enrolled,
 exists(select from public.course_templates t where t.id=r.template_id and t.owner_organisation_id=r.organisation_id and t.archived_at is null) owned,
 c.class_id,r.delivery_type,r.venue,d.defaults
 from private.calendar_receipt q join public.course_runs r on r.id=any(q.run_ids) join private.calendar_runs a on a.id=r.id
 left join private.course_class_assignments c on c.course_id=r.id left join private.training_course_delivery d on d.course_run_id=r.id
 where q.actor_id=auth.uid() or (select manager from private.calendar_actor)"#,
    ),
    Projection::new(
        "calendar_history",
        r#"select s.id,s.course_run_id,s.starts_at,s.ends_at,
 exists(select from public.job_sessions x where x.course_session_id=s.id) or exists(select from private.course_attendance x where x.session_id=s.id)
 or exists(select from private.course_attendance_audit x where x.session_id=s.id) or exists(select from private.course_attendance_evidence x where x.session_id=s.id)
 or exists(select from private.training_session_delivery x where x.course_session_id=s.id) linked
 from public.course_sessions s join private.calendar_details r on s.course_run_id=r.id"#,
    ),
    Projection::new(
        "calendar_recorded",
        r#"select r.id,c.class_id,r.delivery_type,r.venue,d.defaults,x.config,s.starts_at,s.ends_at
 from private.calendar_runs a join public.course_runs r on r.id=a.id join public.course_sessions s on s.course_run_id=r.id
 left join private.course_class_assignments c on c.course_id=r.id left join private.training_course_delivery d on d.course_run_id=r.id
 left join private.training_session_delivery x on d.overrides_enabled and x.course_session_id=s.id
 where r.archived_at is null and s.ends_at>statement_timestamp() and r.organisation_id::text=current_setting('luminovia.series_org',true)"#,
    ),
    Projection::new(
        "copy_source",
        r#"select r.id,r.organisation_id,r.template_id,r.time_zone,r.teaching_language,r.delivery_type,d.defaults,d.overrides_enabled,c.id contact
 from private.calendar_actor a cross join public.course_runs r join private.calendar_runs allowed on allowed.id=r.id
 left join private.training_course_delivery d on d.course_run_id=r.id left join private.course_workspace_settings w on w.run_id=r.id
 left join public.organisation_contacts c on c.id=w.contact_id and c.organisation_id=r.organisation_id and c.archived_at is null
 where a.manager and a.internal and current_setting('request.path',true)='/rpc/copy_training_course' and r.id::text=current_setting('luminovia.copy_source',true)"#,
    ),
    // CREATE OR REPLACE must retain previous column positions and types.
    // The former JSON columns are inert. Only explicit fields follow them.
    Projection::new(
        "copy_template",
        r#"select t.id,null::jsonb data,t.title,t.description,t.created_at,t.syllabus,t.prerequisites,
 t.archived_at,t.building_block_id,t.building_block_source_id,t.owner_organisation_id,t.exam_required from public.course_templates t join private.copy_source r on r.template_id=t.id"#,
    ),
    Projection::new(
        "copy_tasks",
        r#"select i.id,i.label,i.client_visible from private.course_preparation_items i join private.copy_source r on r.id=i.run_id"#,
    ),
    Projection::new(
        "copy_slots",
        r#"select s.id,s.starts_at,s.ends_at,d.config from public.course_sessions s join private.copy_source r on r.id=s.course_run_id
 left join private.training_session_delivery d on d.course_session_id=s.id and r.overrides_enabled"#,
    ),
    Projection::new(
        "copy_offers",
        r#"select j.id,j.created_at,j.title,p.currency,p.gross_amount,p.gross_total_amount,j.rate_unit,p.platform_percent_override platform_percent,j.capacity,
 j.requires_contract,p.training_components->'configuration' components,p.platform_share_per_teaching_day,null::jsonb requirements,
 req.qualification_topics,req.teaching_languages,req.document_evidence_required
 from private.copy_source r join public.jobs j on j.course_run_id=r.id and not j.company_internal
 join private.job_commission_offers p on p.job_id=j.id and p.organisation_id=r.organisation_id and p.pricing_mode='role_split'
 left join private.job_matching_requirements req on req.job_id=j.id where (select offers from private.calendar_actor)"#,
    ),
    Projection::new(
        "copy_versions",
        r#"select j.id,j.lifecycle_version,j.terms_version from public.jobs j cross join private.calendar_actor a
 where a.manager and a.internal and a.offers and j.course_run_id::text=current_setting('luminovia.series_target',true)"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("calendar_","exists(select from private.calendar_actor where active) and current_setting('request.path',true) in ('/rpc/plan_course_series','/rpc/revise_course_series','/rpc/copy_training_course')",&[
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role,user_id","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("membership","organisation_id,user_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null and organisation_id::text=current_setting('luminovia.series_org',true)","select,update(user_id)"),
 ("company","id","public.organisations","archived_at is null and id::text=current_setting('luminovia.series_org',true) and ((select manager from private.calendar_actor) or id in(select organisation_id from private.dashboard_memberships))","select,update(id)"),
 ("templates","id,owner_organisation_id,exam_required,archived_at,building_block_id,building_block_source_id","public.course_templates","(select manager from private.calendar_actor) or owner_organisation_id in(select id from private.calendar_company)","select,update(id)"),
 ("lock_runs","id,template_id","public.course_runs","id in(select id from private.calendar_runs)","select,update(id)"),
 ("log","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id::text=current_setting('luminovia.series_target',true) and action in ('course.run.saved','course.class.changed','course.series.pattern_changed','course.template.duplicated','course.run.duplicated')","insert"),
 ("slots","id,course_run_id,starts_at,ends_at","public.course_sessions","course_run_id::text=current_setting('luminovia.series_target',true) and exists(select from public.course_runs r where r.id=course_run_id and not r.published and r.archived_at is null and r.id in(select id from private.calendar_runs))","select,insert(course_run_id,starts_at,ends_at),delete"),
 ])?;
    c.install("calendar_","current_setting('request.path',true) in ('/rpc/plan_course_series','/rpc/copy_training_course') and exists(select from private.calendar_actor where active)",&[
 ("new_run","id,template_id,organisation_id,time_zone,delivery_type,venue,published,creation_origin,teaching_language","public.course_runs","not published and (organisation_id in(select id from private.calendar_company) or (organisation_id is null and (select manager from private.calendar_actor))) and (creation_origin='company' or (select manager from private.calendar_actor))","select,insert(template_id,organisation_id,time_zone,delivery_type,venue,published,creation_origin,teaching_language)"),
 ("workspace","run_id,contact_id,version","private.course_workspace_settings","run_id::text=current_setting('luminovia.series_target',true) and (select manager and internal from private.calendar_actor)","insert"),
 ("delivery","course_run_id,defaults,overrides_enabled","private.training_course_delivery","course_run_id::text=current_setting('luminovia.series_target',true) and (select manager and internal from private.calendar_actor)","insert"),
 ])?;
    c.install("calendar_","current_setting('request.path',true)='/rpc/plan_course_series' and exists(select from private.calendar_actor where active)",&[
 ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
 ("classes","id","private.course_classes","organisation_id in(select id from private.calendar_company)","select,update(id)"),
 ("presets","id,revision,archived_at,config","private.training_operational_presets","organisation_id in(select id from private.calendar_company) and (select internal and manager from private.calendar_actor)","select,update(id)"),
 ("contacts","id","public.organisation_contacts","archived_at is null and organisation_id in(select id from private.calendar_company)","select,update(id)"),
 ("assignment","course_id,organisation_id,class_id,version","private.course_class_assignments","course_id::text=current_setting('luminovia.series_target',true) and class_id in(select id from private.calendar_classes) and organisation_id in(select id from private.calendar_company)","insert"),
 ("exam","run_id,required,updated_by","private.course_exam_settings","run_id::text=current_setting('luminovia.series_target',true) and updated_by=auth.uid()","insert"),
 ("requests","actor_id,request_id,request_digest,run_ids,organisation_id,time_zone,patterns","private.course_series_requests","actor_id=auth.uid()","select,insert")
 ])?;
    c.install("calendar_","current_setting('request.path',true)='/rpc/revise_course_series' and exists(select from private.calendar_actor where active)",&[
 ("change","actor_id,request_id,patterns","private.course_series_requests","run_ids @> array[nullif(current_setting('luminovia.series_anchor',true),'')::uuid] and (actor_id=auth.uid() or (select manager from private.calendar_actor))","select,update(patterns)"),
 ("lock_slots","id,course_run_id","public.course_sessions","course_run_id in(select id from private.calendar_details)","select,update(id)")
 ])?;
    c.install("copy_write_","current_setting('request.path',true)='/rpc/copy_training_course' and exists(select from private.calendar_actor where manager and internal)",&[
 ("requests","actor_id,request_id,target_run_id,command","private.training_course_copy_requests","actor_id=auth.uid()","select,insert"),
 ("templates","id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required","public.course_templates","owner_organisation_id is null or owner_organisation_id in(select id from private.calendar_company)","select,insert(title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required)"),
 ("topics","template_id,topic_id","public.course_template_topics","template_id in(select template_id from private.copy_source) or template_id::text=current_setting('luminovia.series_target',true)","select,insert"),
 ("overrides","course_session_id,config","private.training_session_delivery","course_session_id in(select id from private.calendar_slots)","insert"),
 ("tasks","run_id,label,client_visible,updated_by","private.course_preparation_items","run_id::text=current_setting('luminovia.series_target',true) and updated_by=auth.uid()","insert")
 ])
}
