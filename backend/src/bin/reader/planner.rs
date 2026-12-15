//! Separate private appointment and global calendar permissions. Subscription
//! digests are exposed only on the owner-bound command connection.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    // A course may be visible while its template or customer is hidden.
    // Scope the slots to the very same set of released runs as their parent.
    Projection::new(
        "planner_runs",
        r#"select r.id,r.organisation_id,r.template_id,t.title,o.name
 from private.delivery_scope a join private.reader_customer_runs released on released.id=a.id
 join public.course_runs r on r.id=a.id and r.published and r.archived_at is null
 left join public.organisations o on o.id=r.organisation_id
 left join public.course_templates t on t.id=r.template_id and
 (a.manager or ((t.owner_organisation_id is null or t.owner_organisation_id=r.organisation_id)
 and (a.teacher or a.learner or (a.client and (t.owner_organisation_id is not null or
 not exists(select from public.course_runs other where other.template_id=t.id and other.organisation_id is distinct from r.organisation_id)
 or exists(select from private.reader_installation where edition<>'internal'))))))
 where current_setting('request.path',true)='/rpc/calendar_course_runs'
 and exists(select from private.reader_identity where operational)
 and (a.manager or a.teacher or a.client or a.learner)"#,
    ),
    Projection::new(
        "planner_course_slots",
        r#"select s.id,s.course_run_id,s.starts_at,s.ends_at from public.course_sessions s
 join private.planner_runs r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "planner_course_topics",
        r#"select l.template_id,l.topic_id,t.label_de,t.label_en
 from public.course_template_topics l join public.topics t on t.id=l.topic_id
 where exists(select from private.planner_runs r where r.template_id=l.template_id and r.title is not null)
 and exists(select from private.reader_identity where operational)"#,
    ),
    Projection::new(
        "planner_metadata",
        r#"select j.id,j.title,
    case when exists(select from private.reader_customer_runs u where u.id=r.id)
    and (exists(select from private.reader_grants where permission='courses.manage')
        or exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id)
        or exists(select from private.delivery_scope v where v.id=r.id and v.teacher))
    then r.id end as course_run_id,
    case when access.id is not null then r.organisation_id end as organisation_id,
    case when access.id is not null then o.name end as organisation_name,
    case when access.id is not null and o.name is null then j.customer_name end as customer_name_fallback
    from private.reader_unblocked_jobs visible join public.jobs j on j.id=visible.id
    left join public.course_runs r on r.id=j.course_run_id left join public.organisations o on o.id=r.organisation_id
    left join private.reader_customer_jobs access on access.id=j.id
    where (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
    or (exists(select from private.reader_roles where role='admin') and exists(select from private.reader_grants where permission='jobs.manage')
    and exists(select from private.reader_installation where edition='internal')))
    and exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=auth.uid() and c.status='confirmed')"#,
    ),
    Projection::new(
        "planner_topics",
        r#"select m.id,t.id as topic_id,t.label_de,t.label_en
    from private.planner_metadata m join public.jobs j on j.id=m.id left join public.course_runs r on r.id=j.course_run_id
    cross join lateral(select topic_id from public.job_requirements where job_id=m.id
    union select topic_id from public.course_template_topics where template_id=r.template_id) link
    join public.topics t on t.id=link.topic_id"#,
    ),
    Projection::new(
        "planner_access",
        r#"select p.id,p.staff,exists(select from private.reader_grants where permission='courses.manage') as manager
 from private.personal_capabilities p cross join private.reader_installation i where i.edition='internal'"#,
    ),
    Projection::new(
        "planner_links",
        r#"select id,label,include_private,expires_at,revoked_at,version,created_at
 from private.calendar_subscriptions where user_id=(select id from private.planner_access)"#,
    ),
    Projection::new(
        "planner_personal",
        r#"select id,title,description,starts_at,ends_at,time_zone,meeting_url,edit_version,user_id,recurrence_series_id
 from public.personal_events where user_id=(select id from private.planner_access)"#,
    ),
    Projection::new(
        "planner_slots",
        r#"select s.id,s.lecturer_id,s.starts_at,s.ends_at,c.job_id,s.claim_id
 from private.planner_access a join public.assignment_sessions s on s.lecturer_id=a.id
 join public.job_claims c on c.id=s.claim_id and c.lecturer_id=a.id
 join private.planner_metadata m on m.id=c.job_id
 where c.status='confirmed' and s.released_at is null
 and current_setting('request.path',true) in ('/rpc/personal_calendar_window','/rpc/calendar_assignment_start','/rpc/my_job_allocation','/rpc/assignment_case_rows')"#,
    ),
    Projection::new(
        "planner_assigned",
        r#"select s.id,j.title,s.starts_at,s.ends_at,j.time_zone
 from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id join public.jobs j on j.id=c.job_id
 join private.planner_access a on a.id=c.lecturer_id and a.id=s.lecturer_id
 where c.status='confirmed' and s.released_at is null"#,
    ),
    Projection::new(
        "planner_reserved",
        r#"select s.starts_at,s.ends_at from public.assignment_sessions s
 where s.lecturer_id=(select id from private.planner_access) and s.released_at is null"#,
    ),
    Projection::new(
        "planner_global",
        r#"select e.id,e.title,e.description,e.starts_at,e.ends_at,e.time_zone,e.link_url,
 e.published,e.archived_at,e.version,e.updated_at from public.global_events e cross join private.planner_access a
 where a.manager or (e.published and e.archived_at is null)"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("planner_write_","exists(select from private.planner_access)",&[
 ("links","id,user_id,label,include_private,token_hash,client_id,rotation_client_id,rotation_expected_version,expires_at,revoked_at,version,created_at,updated_at",
 "private.calendar_subscriptions","user_id=auth.uid()","select,insert(user_id,label,include_private,token_hash,client_id,expires_at),update(rotation_client_id,rotation_expected_version,label,token_hash,include_private,expires_at,revoked_at,version,updated_at)"),
 ("events","id,user_id,title,description,meeting_url,starts_at,ends_at,time_zone,recurrence_series_id,import_key,edit_version",
 "public.personal_events","user_id=auth.uid()","select,insert,update(title,description,meeting_url,starts_at,ends_at,time_zone,edit_version),delete"),
 ("series","id,user_id,request_id,payload_digest,created_count","private.personal_event_series","user_id=auth.uid()",
 "select,insert(user_id,request_id,payload_digest,created_count)"),
 ("commands","actor_id,request_id,request_digest,result","private.calendar_json_command_receipts","actor_id=auth.uid()","select,insert"),
 ])?;
    c.install("planner_write_","(select manager from private.planner_access)",&[
 ("global","id,title,description,starts_at,ends_at,time_zone,link_url,published,archived_at,version,updated_at",
 "public.global_events","true","select,insert(title,description,starts_at,ends_at,time_zone,link_url),update(title,description,starts_at,ends_at,time_zone,link_url,published,archived_at,version,updated_at)"),
 ("requests","actor_id,request_id,payload,result","private.global_event_requests","actor_id=auth.uid()","select,insert"),
 ("audit","actor_id,action,resource_id","public.audit_events","actor_id=auth.uid() and action in ('calendar.global_save','calendar.global_publish','calendar.global_unpublish','calendar.global_archive','calendar.global_recover')","insert"),
 ])
}
