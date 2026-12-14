//! Workflow commands use the same visible task scope as the workbench.
//! Task edits are delegated to the shared task writer in the same transaction.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "workflow_actor",
        r#"select a.id,a.staff,a.jobs,a.courses,p.time_zone,
 nullif(current_setting('luminovia.workflow_task',true),'')::uuid task_id,
 nullif(current_setting('luminovia.workflow_template',true),'')::uuid template_id,
 nullif(current_setting('luminovia.workflow_template_request',true),'')::uuid request_id,
 current_setting('request.path',true) path
 from private.work_actor a join public.profiles p on p.id=a.id
 where a.internal and current_setting('request.path',true) in (
   '/rpc/set_course_closeout_followup_state','/rpc/set_training_escalation_state','/rpc/bulk_work_task_state',
   '/rpc/work_task_detail','/rpc/work_task_history','/rpc/save_work_template','/rpc/apply_work_template',
   '/rpc/withdraw_resource_comment')"#,
    ),
    Projection::new(
        "workflow_task_scope",
        r#"select t.id,coalesce(o.run_id,e.run_id) run_id,r.organisation_id,
 a.jobs or a.id in (t.creator_id,t.assignee_id) can_update,a.path
 from private.workflow_actor a join private.work_visible t on t.id=a.task_id
 left join private.work_closeout o on o.id=t.id and a.path='/rpc/set_course_closeout_followup_state'
 left join private.work_escalations e on e.id=t.id and a.path='/rpc/set_training_escalation_state'
 left join public.course_runs r on r.id=o.run_id
 where a.path in ('/rpc/bulk_work_task_state','/rpc/work_task_history') or o.id is not null or e.id is not null"#,
    ),
    Projection::new(
        "workflow_history",
        r#"select h.id,h.created_at,h.before_state,h.after_state
 from private.workflow_task_scope t join private.work_task_history h on h.task_id=t.id
 where t.path='/rpc/work_task_history'"#,
    ),
    Projection::new(
        "workflow_template_count",
        r#"select (select count(*) from private.work_task_templates w where w.creator_id=a.id) owned
 from private.workflow_actor a where a.path='/rpc/save_work_template'"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
       "workflow_closeout_",
       "exists(select from private.workflow_task_scope where path='/rpc/set_course_closeout_followup_state')",
       &[
          ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
          ("run","id","public.course_runs","id in(select run_id from private.workflow_task_scope) and archived_at is null","select,update(id)"),
          ("platform","enabled","private.platform_lms_settings","singleton and enabled","select,update(enabled)"),
          ("company","id","public.organisations","id in(select organisation_id from private.workflow_task_scope) and archived_at is null","select,update(id)"),
          ("premium","organisation_id","private.company_premium_settings",
           "organisation_id in(select organisation_id from private.workflow_task_scope) and enabled and activation",
           "select,update(organisation_id)"),
       ],
    )?;
    c.install(
       "workflow_update_",
       "exists(select from private.workflow_actor where path in ('/rpc/set_course_closeout_followup_state',
         '/rpc/set_training_escalation_state','/rpc/bulk_work_task_state'))",
       &[
          ("task","id","private.work_tasks","id in(select id from private.workflow_task_scope where can_update or path='/rpc/bulk_work_task_state')",
           "select,update(id)"),
       ],
    )?;
    c.install(
       "workflow_template_write_",
       "exists(select from private.workflow_actor where path='/rpc/save_work_template')",
       &[
          ("row","id,creator_id,title,shared,archived,items,version","private.work_task_templates",
           "(id,creator_id) in(select template_id,id from private.workflow_actor) and (not shared or exists(select from private.workflow_actor where jobs))",
           "select,insert(id,creator_id,title,shared,archived,items),update(title,shared,archived,items,version)"),
       ],
    )?;
    c.install(
       "workflow_template_apply_",
       "exists(select from private.workflow_actor where path='/rpc/apply_work_template')",
       &[
          ("row","id,items,version","private.work_task_templates",
           "not archived and exists(select from private.workflow_actor a where a.template_id=work_task_templates.id
            and (creator_id=a.id or (shared and a.staff)))","select,update(id)"),
          ("receipt","user_id,client_id,template_id,template_version,task_ids","private.work_template_runs",
           "(user_id,client_id) in(select id,request_id from private.workflow_actor)","select,insert"),
       ],
    )?;
    c.install(
       "workflow_comment_",
       "exists(select from private.workflow_actor where path='/rpc/withdraw_resource_comment')",
       &[
          ("row","id,body,deleted_at,version,updated_at","private.resource_comments",
           "author_id=auth.uid() and id in(select comment_id from private.comment_resource_scope)","select,update(body,deleted_at,version,updated_at)"),
          ("revision","comment_id,version,actor_id,previous_body,action","private.resource_comment_revisions",
           "actor_id=auth.uid() and action='withdraw' and comment_id in(select id from private.workflow_comment_row where deleted_at is null)",
           "insert"),
          ("audit","actor_id,action,resource_id","public.audit_events",
           "actor_id=auth.uid() and action='comment.withdrawn' and resource_id in(select id from private.workflow_comment_row where deleted_at is not null)",
           "insert"),
       ],
    )
}
