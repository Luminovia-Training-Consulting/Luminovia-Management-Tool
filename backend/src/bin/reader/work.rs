use super::Projection;
// Scope tasks once, including source-message visibility. The same row boundary
// applies to lists, escalation detail and course closeout.
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "work_actor",
        r#"select p.id,exists(select from private.reader_grants where permission='jobs.manage') as jobs,exists(select from private.reader_grants where permission='courses.manage') as courses,
 exists(select from private.installation_identity where singleton and edition='internal') as internal,
 exists(select from public.user_roles u where u.user_id=p.id and u.role in ('admin','owner','management','senior_lecturer','lecturer')) as staff
 from public.profiles p where p.id=auth.uid() and (select operational from private.reader_identity)"#,
    ),
    Projection::new(
        "work_visible",
        r#"select t.id,t.creator_id,t.assignee_id,t.scope,t.title,t.description,t.state,t.due_at,t.time_zone,
 t.source_message_id,t.version,t.created_at,t.updated_at,p.display_name,m.room_id
 from private.work_tasks t cross join private.work_actor a join public.profiles p on p.id=t.assignee_id
 left join public.messages m on m.id=t.source_message_id
 where ((t.scope='private' and t.creator_id=a.id) or
 (t.scope='operations' and a.staff and (a.jobs or t.creator_id=a.id or t.assignee_id=a.id)))
 and (t.source_message_id is null or (m.id is not null and m.deleted_at is null and exists(select from private.reader_task_rooms room where room.id=m.room_id)))"#,
    ),
    Projection::new(
        "work_assignees",
        r#"select p.id,p.display_name from public.profiles p where p.active
 and exists(select from private.work_actor where jobs)
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('admin','owner','management','senior_lecturer','lecturer'))"#,
    ),
    Projection::new(
        "work_templates",
        r#"select w.id,w.title,w.shared,w.items,w.version,w.archived,w.created_at,w.creator_id
 from private.work_task_templates w cross join private.work_actor a where w.creator_id=a.id or (w.shared and a.staff)"#,
    ),
    Projection::new(
        "work_escalations",
        r#"select e.run_id,t.id from private.training_control_escalations e
 join private.work_visible t on t.id=e.task_id and t.scope='operations'
 where exists(select from private.work_actor where internal)"#,
    ),
    Projection::new(
        "work_closeout",
        r#"select r.id as run_id,t.id from private.course_closeout_reviews v
 join public.course_runs r on r.id=v.course_run_id and r.archived_at is null
 join private.learning_organisations o on o.id=r.organisation_id
 join private.work_visible t on t.id::text in (v.followups->>'attendance',v.followups->>'grade',v.followups->>'submission')
 where exists(select from private.work_actor where internal and courses)"#,
    ),
    Projection::new(
        "work_clients",
        r#"select id from public.organisations where archived_at is null and exists(select from private.work_actor where courses)"#,
    ),
    Projection::new(
        "work_venues",
        r#"select v.id,v.organisation_id,v.revision,v.details,v.is_default,v.archived_at
 from private.training_venues v join private.work_clients c on c.id=v.organisation_id"#,
    ),
    Projection::new(
        "work_presets",
        r#"select p.id,p.organisation_id,p.name,p.revision,p.config from private.training_operational_presets p
 join private.work_clients c on c.id=p.organisation_id where p.archived_at is null and exists(select from private.work_actor where internal)"#,
    ),
    Projection::new(
        "work_drafts",
        r#"select d.id,d.course_run_id,d.job_id,d.state,d.revision,d.updated_at,d.payload
 from private.training_offer_creator_drafts d join private.work_actor a on a.id=d.owner_id
 where a.jobs and a.internal and (d.course_run_id is null or a.courses)
 and (d.state='editing' or (d.state='created' and d.job_id is not null))"#,
    ),
];
