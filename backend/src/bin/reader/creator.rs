use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "creator_actor",
        r#"select a.id,a.courses manager,a.internal,
 a.internal and a.courses and exists(select from private.reader_grants where permission='organisations.manage') enquiries
 from private.work_actor a where a.courses or (a.internal and exists(select from private.reader_roles where role='client'))"#,
    ),
    Projection::new(
        "creator_budget",
        r#"select t.id,b.amount,b.currency,b.rate_unit from public.course_templates t join private.course_template_planning_budgets b on b.template_id=t.id
 cross join private.creator_actor a where a.manager or exists(select from private.dashboard_memberships m where m.organisation_id=t.owner_organisation_id)"#,
    ),
    Projection::new(
        "creator_rows",
        r#"select d.id,d.revision,d.updated_at,d.state,d.course_run_id,d.next_action,d.enquiry_id,d.enquiry_version,d.payload,
 t.title source_title,rt.title course_title,r.organisation_id course_organisation
 from private.course_creator_drafts d join private.creator_actor a on a.id=d.owner_id
 left join public.course_templates t on t.id::text=d.payload#>>'{run,template_id}'
 left join public.course_runs r on r.id=d.course_run_id left join public.course_templates rt on rt.id=r.template_id
 where (d.enquiry_id is null or a.enquiries) and (d.next_action is distinct from 'offer' or a.internal) and
 (a.manager or (d.enquiry_id is null and ((d.state='editing' and t.archived_at is null and t.owner_organisation_id::text=d.payload#>>'{run,organisation_id}'
 and exists(select from private.dashboard_memberships m where m.organisation_id=t.owner_organisation_id))
 or (d.state='created' and d.next_action='course' and exists(select from private.dashboard_memberships m where m.organisation_id=r.organisation_id)))))"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("creator_edit_","current_setting('request.path',true)='/rpc/course_creator_draft_action' and exists(select from private.creator_actor)",&[
 ("drafts","id,owner_id,revision,payload,updated_at,state,course_run_id,next_action,enquiry_id,enquiry_version","private.course_creator_drafts",
 "owner_id=auth.uid() and (enquiry_id is null or (select enquiries from private.creator_actor)) and (next_action is distinct from 'offer' or (select internal from private.creator_actor))",
 "select,insert(id,owner_id,payload,enquiry_id,enquiry_version),update(payload,state,revision,updated_at,course_run_id,next_action)"),
 ("members","user_id,organisation_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null","select,update(user_id)"),
 ("companies","id","public.organisations","archived_at is null and id in(select id from private.editor_companies)","select,update(id)"),
 ("templates","id,owner_organisation_id","public.course_templates","archived_at is null and id in(select id from private.editor_templates)","select,update(id)")
 ])?;
    c.install("operational_","current_setting('request.path',true) in ('/rpc/save_training_operational_preset','/rpc/course_creator_draft_action') and exists(select from private.creator_actor where manager and internal)",&[
 ("company","id","public.organisations","archived_at is null and id::text=current_setting('luminovia.preset_org',true)","select,update(id)"),
 ("presets","id,organisation_id,name,revision,config,archived_at","private.training_operational_presets","organisation_id in(select id from private.operational_company)","select,insert(organisation_id,name,config),update(name,config,revision,archived_at)"),
 ("contacts","id,organisation_id","public.organisation_contacts","archived_at is null and organisation_id in(select id from private.operational_company)","select,update(id)"),
 ("workspace","run_id,contact_id,version","private.course_workspace_settings","contact_id in(select id from private.operational_contacts) and exists(select from public.course_runs r where r.id=run_id and r.organisation_id in(select id from private.operational_company) and r.archived_at is null and not r.published)","insert")
 ])?;
    c.install("creator_copy_","current_setting('request.path',true)='/rpc/duplicate_course_template' and (select manager from private.creator_actor)",&[
 ("templates","id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required","public.course_templates","true","select,insert,update(id)"),
 ("topics","template_id,topic_id","public.course_template_topics","true","select,insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.template.duplicated'","insert")
 ])
}
