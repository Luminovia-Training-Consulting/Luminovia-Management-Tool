//! Course authoring projections. A client sees only its own uncommitted
//! drafts. Never expose a participant, offer, or contract document here.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "editor_actor",
        r#"select courses as manager,jobs from private.work_actor
        where (internal and (courses or exists(select from private.dashboard_memberships)))
        or (not internal and courses and current_setting('request.path',true) in ('/rpc/course_creator_draft_action','/rpc/academy_create_course_draft'))"#,
    ),
    Projection::new(
        "editor_companies",
        r#"select o.id from public.organisations o cross join private.editor_actor a
        where o.archived_at is null and (a.manager or exists(select from private.dashboard_memberships m where m.organisation_id=o.id))"#,
    ),
    Projection::new(
        "editor_templates",
        r#"select t.id,t.owner_organisation_id,t.exam_required,t.archived_at,
        t.building_block_id,t.building_block_source_id from public.course_templates t cross join private.editor_actor a
        where a.manager or exists(select from private.editor_companies o where o.id=t.owner_organisation_id)"#,
    ),
    Projection::new(
        "editor_runs",
        r#"select r.id,r.organisation_id,r.template_id,r.creation_origin,r.time_zone,r.delivery_type,
        r.venue,r.teaching_language,r.published,r.archived_at from public.course_runs r
        join private.editor_templates t on t.id=r.template_id cross join private.editor_actor a
        where a.manager or (r.organisation_id=t.owner_organisation_id and not r.published and r.creation_origin='company'
        and t.building_block_id is null and t.building_block_source_id is null
        and not exists(select from public.jobs j where j.course_run_id=r.id)
        and not exists(select from public.course_enrolments e where e.course_run_id=r.id))"#,
    ),
    Projection::new(
        "editor_slots",
        r#"select s.id,s.course_run_id,s.starts_at,s.ends_at from public.course_sessions s
        join private.editor_runs r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "editor_bindings",
        r#"select r.template_id,r.organisation_id,r.published,r.archived_at,j.status
        from public.course_runs r join private.editor_templates t on t.id=r.template_id left join public.jobs j on j.course_run_id=r.id
        where (select manager from private.editor_actor) or r.organisation_id=t.owner_organisation_id"#,
    ),
    Projection::new(
        "editor_client_drafts",
        r#"select r.id from private.editor_runs r
        join private.editor_templates t on t.id=r.template_id and t.owner_organisation_id=r.organisation_id
        join private.dashboard_memberships m on m.organisation_id=r.organisation_id
        where r.creation_origin='company' and not r.published and t.archived_at is null
        and t.building_block_id is null and t.building_block_source_id is null
        and not exists(select from public.jobs j where j.course_run_id=r.id)
        and not exists(select from public.course_enrolments e where e.course_run_id=r.id)"#,
    ),
];

pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    let definitions: &[super::commands::Definition]=&[
("template","id,title,description,syllabus,prerequisites,exam_required,archived_at,owner_organisation_id","public.course_templates",
        "(select manager from private.editor_actor) or (building_block_id is null and building_block_source_id is null and exists(select from private.editor_companies o where o.id=owner_organisation_id))",
        "select,insert(title,description,syllabus,prerequisites,exam_required,archived_at,owner_organisation_id),update(title,description,syllabus,prerequisites,exam_required,archived_at,owner_organisation_id)"),
        ("topic","template_id,topic_id","public.course_template_topics","exists(select from private.edit_template t where t.id=template_id)","select,insert,delete"),
        ("budget","template_id,amount,currency,rate_unit","private.course_template_planning_budgets","exists(select from private.edit_template t where t.id=template_id)","select,insert,update(amount,currency,rate_unit),delete"),
        ("run","id,template_id,organisation_id,time_zone,delivery_type,venue,published,archived_at,teaching_language,creation_origin","public.course_runs",
        "not exists(select from public.jobs j where j.course_run_id=course_runs.id) and ((select manager from private.editor_actor)
        or (not published and creation_origin='company' and exists(select from private.edit_template t where t.id=course_runs.template_id
        and t.owner_organisation_id=course_runs.organisation_id and t.archived_at is null)
        and not exists(select from public.course_enrolments e where e.course_run_id=course_runs.id)))",
        "select,insert(template_id,organisation_id,time_zone,delivery_type,venue,published,archived_at,teaching_language,creation_origin),update(template_id,time_zone,delivery_type,venue,published,archived_at,teaching_language)"),
        ("slot","id,course_run_id,starts_at,ends_at","public.course_sessions","exists(select from private.edit_run r where r.id=course_run_id)","select,insert(course_run_id,starts_at,ends_at),delete"),
        ("exam","run_id,required,updated_by","private.course_exam_settings","updated_by=auth.uid() and exists(select from private.edit_run r where r.id=run_id)","insert"),
        ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('course.run.saved','course.template.saved')","insert")
    ];
    access.install(
        "edit_",
        "exists(select from private.editor_actor)",
        definitions,
    )
}
