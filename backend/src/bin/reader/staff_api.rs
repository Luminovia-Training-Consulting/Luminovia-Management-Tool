use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "favourite_actor",
        r#"select i.id from private.reader_identity i cross join private.reader_installation a
 where i.operational and a.edition='internal'
 and current_setting('request.path',true) in ('/rpc/my_favourites','/rpc/set_favourite')"#,
    ),
    Projection::new(
        "favourite_organisations",
        r#"select o.id,o.name from public.organisations o cross join private.favourite_actor a
 where o.archived_at is null and (
 exists(select from private.reader_grants where permission in ('organisations.manage','courses.manage') and
     (permission='organisations.manage' or exists(select from public.course_runs r where r.organisation_id=o.id)))
 or exists(select from private.dashboard_memberships m where m.organisation_id=o.id)
 or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
     and not exists(select from private.reader_company_blocks b where b.organisation_id=o.id)
     and exists(select from public.course_runs r join private.reader_customer_runs v on v.id=r.id
       join public.jobs j on j.course_run_id=r.id join public.job_claims c on c.job_id=j.id
       where r.organisation_id=o.id and c.lecturer_id=a.id and c.status='confirmed')))"#,
    ),
    Projection::new(
        "favourite_targets",
        r#"select 'topic'::text kind,t.id,t.label_de label from public.topics t
 where t.archived_at is null and t.label_de is not null and exists(select from private.favourite_actor)
 union all select 'organisation',id,name from private.favourite_organisations where name is not null"#,
    ),
    Projection::new(
        "favourite_items",
        r#"select f.kind,f.resource_id,f.created_at from private.personal_favourites f
 join private.favourite_actor a on a.id=f.user_id"#,
    ),
    Projection::new(
        "staff_time_actor",
        r#"select p.id,p.time_zone,exists(select from private.reader_grants where permission='finance.manage') review
 from private.reader_identity i join public.profiles p on p.id=i.id cross join private.reader_installation a
 where i.operational and a.edition='internal' and current_setting('request.path',true) in
 ('/rpc/timesheets','/rpc/timesheet_history','/rpc/save_timesheet','/rpc/manage_timesheet')"#,
    ),
    // Preserve the old positions for in-place view upgrades. Do not make
    // future private columns part of the API by serialising the entire row.
    Projection::new(
        "staff_time_items",
        r#"select t.id,t.starts_at,t.ends_at,t.break_minutes,null::jsonb item,c.id claim_id,j.id job_id,j.title,j.time_zone,p.display_name lecturer_name,t.lecturer_id=a.id own,
 t.session_id,t.lecturer_id,t.note,t.state,t.version,t.reviewed_by,t.reviewed_at,t.review_note,t.created_at,t.updated_at
 from private.staff_time_actor a join private.teaching_timesheets t on a.review or t.lecturer_id=a.id
 join public.assignment_sessions s on s.id=t.session_id join public.job_claims c on c.id=s.claim_id
 join public.jobs j on j.id=c.job_id join public.profiles p on p.id=t.lecturer_id
 where current_setting('request.path',true)='/rpc/timesheets'
 or (t.id=nullif(current_setting('luminovia.time_id',true),'')::uuid
 and (t.lecturer_id=a.id or current_setting('request.path',true)<>'/rpc/save_timesheet'))"#,
    ),
    Projection::new(
        "staff_time_history",
        r#"select h.id,h.timesheet_id,h.actor_id,h.action,h.before_state,h.after_state,h.created_at
 from private.teaching_timesheet_history h join private.staff_time_items t on t.id=h.timesheet_id
 where current_setting('request.path',true)='/rpc/timesheet_history'"#,
    ),
    Projection::new(
        "staff_time_sessions",
        r#"select s.id,c.id claim_id,j.id job_id,j.title,s.starts_at,s.ends_at,j.time_zone,
 null::boolean editable,exists(select from public.invoice_items i where i.claim_id=c.id) invoiced
 from private.staff_time_actor a join public.assignment_sessions s on s.lecturer_id=a.id and s.released_at is null
 join public.job_claims c on c.id=s.claim_id and c.lecturer_id=a.id and c.status='confirmed'
 join public.jobs j on j.id=c.job_id"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    clock_commands(c)?;
    c.install("favourite_write_", "current_setting('request.path',true)='/rpc/set_favourite' and exists(select from private.favourite_actor)",&[
        ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
        ("add","user_id,kind,resource_id","private.personal_favourites",
         "user_id=auth.uid() and (kind,resource_id) in(select kind,id from private.favourite_targets)",
         "insert(user_id,kind,resource_id)"),
        ("remove","user_id,kind,resource_id","private.personal_favourites",
         "user_id=auth.uid() and kind in ('topic','organisation')","select,delete"),
    ])?;
    c.install("staff_mail_","current_setting('request.path',true)='/rpc/queue_mail_connection_test' and exists(select from private.oversight_actor where mail and writable)",&[
 ("installation","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role,user_id","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("tests","id,protocol,settings_version,requested_by","private.mail_connection_tests","requested_by=auth.uid() and (protocol='smtp' or (protocol='imap' and (select edition='internal' from private.oversight_actor)))","select(id),insert(protocol,settings_version,requested_by)"),
 ("log","actor_id,settings_version,action,details","private.mail_configuration_audit","actor_id=auth.uid() and action in ('smtp_tested','imap_tested')","insert")
 ])?;
    // Only the command login can look up an exact match. No digest is selected.
    c.install("staff_token_","current_setting('request.path',true)='/rpc/use_account_api_token' and exists(select from private.installation_identity where singleton and edition='internal')",&[
 ("meter","id,user_id,scopes,expires_at,revoked_at,window_started_at,window_requests,last_used_at","private.account_api_tokens",
 "id::text=current_setting('luminovia.service_token',true) and secret_hash=decode(nullif(current_setting('luminovia.service_digest',true),''),'hex')","select,update(window_started_at,window_requests,last_used_at)"),
 ("profile","id","public.profiles","id in(select user_id from private.staff_token_meter) and active","select,update(id)"),
 ("account","id","auth.users","id in(select id from private.staff_token_profile) and email_confirmed_at is not null and to_jsonb(users)->>'deleted_at' is null and coalesce((to_jsonb(users)->>'banned_until')::timestamptz<=now(),true)","select"),
 ("grants","user_id,scopes","private.account_api_access","user_id in(select id from private.staff_token_profile)","select"),
 ("rights","user_id,role","public.user_roles","user_id in(select id from private.staff_token_profile) and role in ('admin','management')","select"),
 ("permissions","role,permission","public.role_permissions","role in(select role from private.staff_token_rights) and permission in ('courses.manage','jobs.manage')","select"),
 ])
}

// These are single-table write projections, restricted to the authenticated
// actor and the one timesheet selected inside this transaction.
fn clock_commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("staff_clock_",r#"exists(select from private.staff_time_actor a where
      (current_setting('request.path',true)='/rpc/save_timesheet'
        and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')))
      or (current_setting('request.path',true)='/rpc/manage_timesheet'
        and (a.review or exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')))))"#,&[
        ("profiles","id,active","public.profiles",
         "id=auth.uid() or id in(select lecturer_id from private.staff_time_items)","select,update(id)"),
        ("sessions","id,claim_id,lecturer_id,starts_at,ends_at,released_at","public.assignment_sessions",
         "id=nullif(current_setting('luminovia.time_session',true),'')::uuid and (lecturer_id=auth.uid() or (id,lecturer_id) in(select session_id,lecturer_id from private.staff_time_items))","select"),
        ("claims","id,status,lecturer_id","public.job_claims",
         "(id,lecturer_id) in(select claim_id,lecturer_id from private.staff_clock_sessions)","select,update(id)"),
        ("billed","claim_id","public.invoice_items","claim_id in(select id from private.staff_clock_claims)","select"),
        ("rows","id,session_id,lecturer_id,starts_at,ends_at,break_minutes,note,state,version,reviewed_by,reviewed_at,review_note,created_at,updated_at","private.teaching_timesheets",
         r#"id=nullif(current_setting('luminovia.time_id',true),'')::uuid
         and (session_id,lecturer_id) in (select id,lecturer_id from private.staff_clock_sessions)
         and (lecturer_id=auth.uid() or (current_setting('request.path',true)='/rpc/manage_timesheet' and exists(select from private.staff_time_actor where review)))"#,
         "select,insert(id,session_id,lecturer_id,starts_at,ends_at,break_minutes,note),update(starts_at,ends_at,break_minutes,note,state,version,reviewed_by,reviewed_at,review_note,updated_at)"),
        ("events","timesheet_id,actor_id,action,before_state,after_state","private.teaching_timesheet_history",
         "actor_id=auth.uid() and timesheet_id in(select id from private.staff_time_items) and action in('saved','submit','approve','reject','request_correction')","insert"),
        ("requests","actor_id,request_id,payload,result","private.teaching_timesheet_requests",
         "current_setting('request.path',true)='/rpc/manage_timesheet' and actor_id=auth.uid() and request_id=nullif(current_setting('luminovia.time_request',true),'')::uuid","select,insert"),
        ("audit","actor_id,action,resource_id","public.audit_events",
         "actor_id=auth.uid() and resource_id in(select id from private.staff_time_items) and action in('timesheet.saved','timesheet.submit','timesheet.approve','timesheet.reject','timesheet.request_correction')","insert"),
        ("notice","user_id,kind,resource_id,created_at,read_at","public.notifications",
         "current_setting('request.path',true)='/rpc/manage_timesheet' and exists(select from private.staff_time_actor where review) and kind='timesheet_reviewed' and (user_id,resource_id) in(select lecturer_id,id from private.staff_time_items)",
         "select,insert(user_id,kind,resource_id),update(read_at,created_at)"),
    ])
}
