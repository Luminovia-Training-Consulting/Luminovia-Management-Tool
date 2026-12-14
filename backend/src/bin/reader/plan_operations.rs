//! Operations plans require a restricted projection for archived presets,
//! explicit company contact selections and privately owned workflows.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "plan_ops_actor",
        r#"select a.id,a.courses,a.jobs from private.work_actor a
 where a.internal and current_setting('request.path',true)='/rpc/platform_json_plan'"#,
    ),
    Projection::new(
        "plan_ops_dispatch",
        r#"select o.id,c.id contact_id
 from public.organisations o cross join private.plan_ops_actor a
 left join private.company_dispatch_settings s on s.organisation_id=o.id
 left join public.organisation_contacts c on c.organisation_id=o.id and c.id=s.contact_id and c.archived_at is null
 where o.archived_at is null and (a.jobs or exists(select from private.reader_grants where permission='organisations.manage')
 or exists(select from private.dashboard_memberships m where m.organisation_id=o.id))"#,
    ),
    Projection::new(
        "plan_ops_presets",
        r#"select p.id,p.organisation_id,p.name,p.config,p.revision,p.archived_at is not null archived
 from private.training_operational_presets p join private.work_clients c on c.id=p.organisation_id
 where exists(select from private.plan_ops_actor where courses)"#,
    ),
    Projection::new(
        "plan_ops_templates",
        r#"select w.id,w.version,w.title,w.shared,w.archived,w.items
 from private.work_task_templates w join private.plan_ops_actor a on a.id=w.creator_id where not w.shared or a.jobs"#,
    ),
    Projection::new(
        "plan_ops_template_count",
        r#"select count(*) total from private.work_task_templates w
 join private.plan_ops_actor a on a.id=w.creator_id"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("plan_ops_","exists(select from private.plan_ops_actor)",&[
 ("course_lock","id","public.course_runs","archived_at is null and (select courses from private.plan_ops_actor)","select,update(id)"),
 ("company_lock","id","public.organisations","id in(select id from private.plan_ops_dispatch)","select,update(id)"),
 ("workflow","id,creator_id,title,shared,archived,items,version","private.work_task_templates","creator_id=auth.uid() and (not shared or (select jobs from private.plan_ops_actor))","select,insert(creator_id,title,shared,archived,items),update(title,shared,archived,items,version)")
 ])
}
