//! Paid Academy facts, with account, licence and target scoping at the reader boundary.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "academy_actor",
        r#"select a.id,a.operational,a.participant,i.expires_at,
 nullif(current_setting('luminovia.academy_course',true),'')::uuid course_id,
 nullif(current_setting('luminovia.academy_member',true),'')::uuid member_id,
 exists(select from private.reader_grants where permission='courses.manage') courses,
 exists(select from private.reader_grants where permission='jobs.manage') jobs,
 exists(select from private.reader_grants where permission='organisations.manage') organisations,
 exists(select from private.reader_roles where role='client') client,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) teacher,
 exists(select from auth.users u join public.user_roles r on r.user_id=u.id
   join public.role_permissions p on p.role=r.role and p.permission='courses.manage'
   where u.id=a.id and u.email_confirmed_at is not null and r.role in ('admin','management')) administrator,
 exists(select from auth.users u join public.user_roles r on r.user_id=u.id
   join public.role_permissions p on p.role=r.role and p.permission='courses.manage'
   where u.id=a.id and u.email_confirmed_at is not null and r.role='admin') admin
 from private.reader_identity a cross join private.reader_installation i
 where i.edition<>'internal' and (a.operational or a.participant)
   and i.licensed_release=i.installed_release
   and statement_timestamp()>=i.starts_at
   and (statement_timestamp()<i.expires_at or statement_timestamp()<i.grace_until)"#,
    ),
    Projection::new(
        "academy_organisations",
        r#"select o.id,o.name,o.time_zone from public.organisations o cross join private.academy_actor a
 where o.archived_at is null and (
   (current_setting('request.path',true)='/rpc/academy_administration' and a.administrator)
   or (current_setting('request.path',true)='/rpc/academy_course_draft_options'
       and a.courses and statement_timestamp()<a.expires_at)
   or (current_setting('request.path',true)='/rpc/academy_lecturer_block_organisations'
       and a.operational and (a.organisations or (a.client and exists(
         select from public.client_organisation_memberships m
         where m.organisation_id=o.id and m.user_id=a.id and m.removed_at is null)))))"#,
    ),
    Projection::new(
        "academy_members",
        r#"select p.id,p.display_name,p.active,u.email_confirmed_at is not null confirmed,
 coalesce(d.enabled,false) delegated,coalesce(d.version,0) version,roles.names roles
 from public.profiles p join auth.users u on u.id=p.id
 cross join private.academy_actor a
 cross join lateral (select array(select ur.role from public.user_roles ur
    where ur.user_id=p.id order by ur.role collate "C") names) roles
 left join private.academy_management_delegations d on d.user_id=p.id
 where cardinality(roles.names)>0 and roles.names <@ array['management','client','lecturer','participant']
 and (
   (a.administrator and current_setting('request.path',true)='/rpc/academy_administration'
    and (a.admin or not (roles.names && array['management','client'])))
   or (a.admin and a.operational and p.id=a.member_id and p.id<>a.id and (
       current_setting('request.path',true)='/rpc/academy_member_roles'
       or (current_setting('request.path',true)='/rpc/academy_set_management'
           and statement_timestamp()<a.expires_at))))"#,
    ),
    Projection::new(
        "academy_member_assignments",
        r#"select r.role,c.id,c.name from private.academy_members p
 join public.user_roles r on r.user_id=p.id
 left join lateral (
   select o.id,o.name from public.client_organisation_memberships m
   join public.organisations o on o.id=m.organisation_id
   where r.role='client' and m.user_id=p.id and m.removed_at is null
   union all
   select o.id,o.name from private.company_participant_memberships m
   join public.organisations o on o.id=m.organisation_id
   where r.role='participant' and m.user_id=p.id and m.status='active'
 ) c on true where current_setting('request.path',true)='/rpc/academy_member_roles'"#,
    ),
    Projection::new(
        "academy_archive_courses",
        r#"select r.id,r.published,r.archived_at,r.organisation_id,r.time_zone,t.title,o.name organisation_name
 from public.course_runs r join public.course_templates t on t.id=r.template_id
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 cross join private.academy_actor a
 where a.courses and current_setting('request.path',true)='/rpc/academy_course_archive_runs'"#,
    ),
    Projection::new(
        "academy_archive_start",
        r#"select r.id,min(s.starts_at) starts_at from private.academy_archive_courses r
 join public.course_sessions s on s.course_run_id=r.id group by r.id"#,
    ),
    Projection::new(
        "academy_draft_templates",
        r#"select t.id,t.title,t.owner_organisation_id from public.course_templates t
 cross join private.academy_actor a where t.archived_at is null and a.courses
 and statement_timestamp()<a.expires_at and current_setting('request.path',true)='/rpc/academy_course_draft_options'"#,
    ),
    Projection::new(
        "academy_target_course",
        r#"select r.id,r.organisation_id,r.published,r.time_zone,r.delivery_type,r.venue
 from private.academy_actor a join public.course_runs r on r.id=a.course_id and r.archived_at is null
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 where a.courses and (
   current_setting('request.path',true)='/rpc/academy_course_publication'
   or (statement_timestamp()<a.expires_at and (
     current_setting('request.path',true)='/rpc/academy_draft_schedule'
     or (a.jobs and current_setting('request.path',true)='/rpc/academy_course_instructor_candidates'))))"#,
    ),
    Projection::new(
        "academy_target_draft",
        r#"select r.*,d.schedule_revision,d.learner_capacity,
 exists(select from public.jobs j where j.course_run_id=r.id) has_jobs,
 exists(select from public.course_enrolments e where e.course_run_id=r.id) has_enrolments,
 exists(select from public.course_sessions s where s.course_run_id=r.id and (
   exists(select from private.course_attendance a where a.session_id=s.id)
   or exists(select from private.course_attendance_audit a where a.session_id=s.id)
   or exists(select from private.course_attendance_evidence a where a.session_id=s.id))) has_attendance
 from private.academy_target_course r join private.academy_course_draft_requests d on d.run_id=r.id
 where current_setting('request.path',true) in ('/rpc/academy_course_publication','/rpc/academy_draft_schedule')"#,
    ),
    Projection::new(
        "academy_draft_slots",
        r#"select s.id,s.starts_at,s.ends_at from private.academy_target_draft d
 join public.course_sessions s on s.course_run_id=d.id
 where not (d.published or d.has_jobs or d.has_enrolments or d.has_attendance)
 and current_setting('request.path',true)='/rpc/academy_draft_schedule'"#,
    ),
    Projection::new(
        "academy_candidates",
        r#"select p.id,p.display_name name,
 (select c.id from private.academy_course_instructors i join public.job_claims c on c.id=i.claim_id
  where i.course_id=r.id and i.instructor_id=p.id and i.released_at is null and c.status='confirmed') assignment_id
 from public.profiles p cross join private.academy_target_course r where p.active
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))
 and not exists(select from private.company_lecturer_blocks b where b.organisation_id=r.organisation_id
   and b.lecturer_id=p.id and b.blocked)
 and current_setting('request.path',true)='/rpc/academy_course_instructor_candidates'"#,
    ),
    Projection::new(
        "academy_timetable_slots",
        r#"select s.id session_id,r.id course_run_id,t.title course_title,s.starts_at,s.ends_at,r.time_zone,r.venue,r.delivery_type
 from public.course_sessions s join public.course_runs r on r.id=s.course_run_id and r.archived_at is null
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 join public.course_templates t on t.id=r.template_id cross join private.academy_actor a
 where current_setting('request.path',true)='/rpc/academy_timetable'
 and isfinite(s.starts_at) and isfinite(s.ends_at)
 and (
   a.courses
   or (a.teacher and not exists(select from private.company_lecturer_blocks b
       where b.organisation_id=o.id and b.lecturer_id=a.id and b.blocked)
       and exists(select from private.academy_course_instructors i
       join public.job_claims c on c.id=i.claim_id and c.lecturer_id=a.id and c.status='confirmed'
       join public.jobs j on j.id=c.job_id and j.course_run_id=r.id
       where i.course_id=r.id and i.instructor_id=a.id and i.released_at is null))
   or (a.client and exists(select from public.client_organisation_memberships m
       where m.organisation_id=o.id and m.user_id=a.id and m.removed_at is null))
   or (exists(select from public.user_roles ur where ur.user_id=a.id and ur.role='participant')
      and exists(select from private.company_participant_memberships m
       where m.organisation_id=o.id and m.user_id=a.id and m.status='active')
      and exists(select from public.course_enrolments e where e.course_run_id=r.id
       and e.user_id=a.id and e.status in ('enrolled','completed')))
 )"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
        "academy_admin_lock_",
        "current_setting('request.path',true) in ('/rpc/academy_create_organisation','/rpc/academy_set_management') and exists(select from private.academy_actor where administrator and statement_timestamp()<expires_at)",
        &[
            ("installation","installation_id","private.installation_identity","singleton and edition<>'internal'","select,update(installation_id)"),
            ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
            ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
        ],
    )?;
    c.install(
        "academy_create_",
        "current_setting('request.path',true)='/rpc/academy_create_organisation' and exists(select from private.academy_actor where administrator and statement_timestamp()<expires_at)",
        &[
            ("organisation","id,name,time_zone","public.organisations","archived_at is null","select,insert(name,time_zone)"),
            ("requests","actor_id,request_id,name,time_zone,organisation_id","private.academy_organisation_requests","actor_id=auth.uid()","select,insert"),
            ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='academy.organisation.created'","insert"),
        ],
    )?;
    c.install(
        "academy_manage_",
        "current_setting('request.path',true)='/rpc/academy_set_management' and exists(select from private.academy_actor where admin and statement_timestamp()<expires_at)",
        &[
            ("member_lock","id","public.profiles","id in(select id from private.academy_members)","select,update(id)"),
            ("role_lock","role","public.user_roles","user_id in(select id from private.academy_members)","select,update(role)"),
            ("management_role","user_id,role","public.user_roles",
             "role='management' and user_id in(select id from private.academy_members where
              (roles=array['lecturer'] and active and confirmed and not delegated)
              or (roles=array['lecturer','management'] and delegated))",
             "select,insert,delete"),
            ("delegation","user_id,enabled,version,updated_by,updated_at","private.academy_management_delegations",
             "user_id in(select id from private.academy_members where roles in (array['lecturer'],array['lecturer','management']))",
             "select,insert(user_id,enabled,version,updated_by),update(enabled,version,updated_by,updated_at)"),
            ("audit","actor_id,action,resource_id,details","public.audit_events",
             "actor_id=auth.uid() and resource_id in(select id from private.academy_members)
              and action in ('academy.management.delegated','academy.management.revoked')","insert"),
        ],
    )
}
