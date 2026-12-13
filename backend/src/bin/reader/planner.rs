//! Separate private appointment and global calendar permissions. Subscription
//! digests are exposed only on the owner-bound command connection.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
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
        r#"select id,title,description,starts_at,ends_at,time_zone,meeting_url,edit_version
 from public.personal_events where user_id=(select id from private.planner_access)"#,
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
