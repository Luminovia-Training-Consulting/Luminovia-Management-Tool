//! Personal data is bound to the current account or a visible profile.
//! Only the account owner receives email. Staff profile details require users.manage.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "directory_roles",
        r#"select u.user_id,u.role from private.reader_identity a join public.user_roles u on u.user_id=a.id
 where current_setting('request.path',true)='/rpc/session_directory' and (a.operational or a.guest or a.participant)"#,
    ),
    Projection::new(
        "directory_people",
        r#"select p.id,p.luminovia_user_id,p.display_name,p.bio_de,p.bio_en,p.phone,p.time_zone,p.locale,p.active
 from private.reader_identity a cross join public.profiles p
 where current_setting('request.path',true)='/rpc/session_directory'
 and ((p.id=a.id and (a.operational or a.guest or a.participant))
 or (a.operational and exists(select from private.reader_grants where permission='users.manage')))"#,
    ),
    Projection::new(
        "directory_skills",
        r#"select t.user_id,t.topic_id,t.verified,t.valid_until
 from public.lecturer_topics t cross join private.reader_identity a
 where current_setting('request.path',true)='/rpc/session_directory' and a.operational
 and (t.user_id=a.id or exists(select from private.reader_grants where permission='qualifications.verify'))"#,
    ),
    Projection::new(
        "directory_topics",
        r#"select id,label_de,label_en,kind,parent_id,aliases,archived_at,version,description_de,description_en
 from public.topics where current_setting('request.path',true)='/rpc/session_directory'
 and exists(select from private.reader_identity where operational)"#,
    ),
    Projection::new(
        "profiles_account",
        r#"select a.operational,to_jsonb(p) as profile,u.email::text as email
 from private.reader_identity a join public.profiles p on p.id=a.id left join auth.users u on u.id=p.id
 where (a.operational or a.guest) and (select edition='internal' from private.reader_installation)
 and current_setting('request.path',true) in ('/rpc/account_me','/rpc/save_account_profile')"#,
    ),
    Projection::new(
        "profiles_actor",
        r#"select a.id,current_setting('request.path',true) as path,
 nullif(current_setting('luminovia.profile_user',true),'')::uuid as target,
 exists(select from private.reader_roles where role='client') as client,
 exists(select from private.reader_grants where permission='reviews.manage') as moderator
 from private.reader_identity a where a.operational and (select edition='internal' from private.reader_installation)"#,
    ),
    Projection::new(
        "profiles_welcome",
        r#"select w.step,w.status,w.version from private.profiles_actor a
 left join private.welcome_progress w on w.user_id=a.id where a.path in ('/rpc/get_welcome_progress','/rpc/save_welcome_progress')"#,
    ),
    Projection::new(
        "profiles_target",
        r#"select p.id,a.moderator,a.path,a.client,
 exists(select from public.user_roles where user_id=p.id and role in ('lecturer','senior_lecturer')) as lecturer
 from private.profiles_actor a join private.profile_people p on
 ((a.path='/rpc/own_profile_details' and p.id=a.id) or
 (a.path in ('/rpc/person_profile','/rpc/profile_courses') and p.id=a.target))"#,
    ),
    Projection::new(
        "profiles_details",
        r#"select t.id,t.lecturer,t.moderator,p.luminovia_user_id,p.display_name,p.bio_de,p.bio_en,p.time_zone,
 d.country,d.teaching_experience,d.languages,d.labels from private.profiles_target t
 join public.profiles p on p.id=t.id and p.active left join public.profile_details d on d.user_id=p.id
 where t.path in ('/rpc/person_profile','/rpc/own_profile_details')"#,
    ),
    Projection::new(
        "profiles_topics",
        r#"select t.id,t.label_de,t.label_en,t.kind,l.verified,l.valid_until from private.profiles_target a
 join public.lecturer_topics l on l.user_id=a.id join public.topics t on t.id=l.topic_id
 left join private.staff_contact_visibility v on v.user_id=a.id
 where a.path='/rpc/person_profile' and (a.id=auth.uid() or case when a.client
 then exists(select from private.dashboard_memberships) and coalesce(v.topics_visible,true)
 else exists(select from private.reader_grants where permission='qualifications.verify') end)"#,
    ),
    Projection::new(
        "profiles_delivery",
        r#"select s.actual_start as starts_at,s.actual_end as ends_at,t.break_minutes
 from private.profiles_target p join public.assignment_sessions a on p.id=a.lecturer_id
 join private.delivery_records r on r.session_id=a.id and r.status='confirmed'
 join private.delivery_submissions s on s.id=r.latest_submission_id and s.session_id=a.id and s.lecturer_id=a.lecturer_id
 left join private.teaching_timesheets t on t.session_id=a.id and t.lecturer_id=a.lecturer_id and t.state='approved'
 and t.starts_at=s.actual_start and t.ends_at=s.actual_end
 where p.lecturer and p.path in ('/rpc/person_profile','/rpc/own_profile_details') and s.actual_end<=now()
 union all select t.starts_at,t.ends_at,t.break_minutes from private.teaching_timesheets t
 join private.profiles_target p on p.id=t.lecturer_id
 where p.lecturer and p.path in ('/rpc/person_profile','/rpc/own_profile_details') and t.state='approved' and t.ends_at<=now()
 and not exists(select from private.delivery_records r where r.session_id=t.session_id)"#,
    ),
    Projection::new(
        "profiles_courses",
        r#"select r.id,r.template_id,t.title,r.time_zone,s.starts_at,s.ends_at,
 (e.user_id is not null or exists(select from private.reader_grants where permission='courses.manage')
 or exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id)
 or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 and exists(select from public.jobs h join public.job_claims k on k.job_id=h.id
 where h.course_run_id=r.id and k.lecturer_id=auth.uid() and k.status='confirmed')
 and not exists(select from private.company_lecturer_blocks b where b.organisation_id=r.organisation_id and b.lecturer_id=auth.uid() and b.blocked))) as can_open
 from private.profiles_target a join public.job_claims c on c.lecturer_id=a.id and c.status='confirmed'
 join public.jobs j on j.id=c.job_id join public.course_runs r on r.id=j.course_run_id
 join private.profile_premium p on p.id=r.organisation_id join public.course_templates t on t.id=r.template_id
 join public.assignment_sessions s on s.claim_id=c.id
 left join public.course_enrolments e on e.course_run_id=r.id and e.user_id=auth.uid() and e.status in ('enrolled','completed')
 where a.path='/rpc/profile_courses' and (a.id=auth.uid() or case when a.client then
 exists(select from private.dashboard_memberships m where m.organisation_id=r.organisation_id)
 else a.moderator or exists(select from private.reader_grants where permission in ('jobs.manage','courses.manage'))
 or (e.user_id is not null and exists(select from private.reader_roles where role='participant')
 and exists(select from private.company_participant_memberships m where m.user_id=auth.uid() and m.status='active' and m.organisation_id=r.organisation_id)) end)"#,
    ),
    Projection::new(
        "profiles_course_topics",
        r#"select c.template_id,t.id from public.course_template_topics c join public.topics t on t.id=c.topic_id
 where exists(select from private.profiles_courses r where r.template_id=c.template_id)"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("profiles_write_","exists(select from private.profiles_actor where path='/rpc/save_profile_details')",&[
 ("details","user_id,country,languages,teaching_experience,labels,updated_at","public.profile_details","user_id=auth.uid()","select,insert(user_id,country,languages,teaching_experience,labels),update(country,languages,teaching_experience,labels,updated_at)"),
 ("audit","actor_id,action,resource_id","public.audit_events","actor_id=auth.uid() and resource_id=auth.uid() and action='profile.details.saved'","insert")
 ])?;
    c.install(
        "profiles_write_",
        "exists(select from private.profiles_actor where path='/rpc/save_welcome_progress')",
        &[(
            "welcome",
            "user_id,step,status,version,updated_at",
            "private.welcome_progress",
            "user_id=auth.uid()",
            "select,insert(user_id,step,status,version),update(step,status,version,updated_at)",
        )],
    )?;
    c.install("profiles_write_","current_setting('request.path',true)='/rpc/save_account_profile' and exists(select from private.profiles_account)",&[
 ("account","id,display_name,bio_de,bio_en,phone,time_zone,locale","public.profiles","id=auth.uid() and active","select,update(display_name,bio_de,bio_en,phone,time_zone,locale)")
 ])
}
