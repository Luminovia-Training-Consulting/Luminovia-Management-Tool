//! Paid Academy facts, with account, licence and target scoping at the reader boundary.
use super::{Projection, commands::Commands};

// One licence row even for an empty installation. The remaining rows
// contain no contact data, persistent IDs or timestamps. A per-statement
// token keeps alternative email matches for one reservation together.
macro_rules! seat_facts {
    ($scope:literal) => {
        concat!("with scope as materialized (", $scope, r#"),
 holders as materialized (
    select u.id,lower(u.email) email,u.created_at
    from auth.users u join public.profiles p on p.id=u.id and p.active
    where exists(select from scope) and exists(select from public.user_roles r where r.user_id=u.id)
 ),
 requests as materialized (
    select gen_random_uuid() token,q.user_id,q.email,q.created_at
    from private.academy_account_requests q join scope s using(installation_id)
    where q.status in ('reserved','cleanup')
 )
 select 'licence'::text kind,seat_limit,null::uuid token,null::boolean bound,
    null::boolean holder_id,null::boolean holder_email,null::boolean holder_new,
    null::boolean member_id,null::boolean member_email,null::boolean member_new from scope
 union all
 select 'holder',null,null,null,null,null,null,null,null,null from holders
 union all
 select 'request',null,q.token,q.user_id is not null,
    by_id.id is not null,by_mail.id is not null,by_mail.created_at>=q.created_at,
    u.id=q.user_id,lower(u.email)=q.email,u.created_at>=q.created_at
 from requests q cross join scope s
 left join holders by_id on by_id.id=q.user_id
 left join holders by_mail on q.user_id is null and by_mail.email=q.email
 left join auth.users u on u.id=s.member_id and (q.user_id is null or u.id=q.user_id)"#)
    }
}
pub(super) use seat_facts;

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
 coalesce(d.enabled,false) delegated,d.version::integer version,roles.names roles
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
       or (current_setting('request.path',true) in ('/rpc/academy_set_management','/rpc/academy_set_member_role')
           and statement_timestamp()<a.expires_at)))
   or (a.administrator and p.id=a.member_id and p.id<>a.id
       and (a.admin or not (roles.names && array['management','client']))
       and current_setting('request.path',true)='/rpc/academy_set_member_active'
       and statement_timestamp()<a.expires_at))"#,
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
 ) c on true where current_setting('request.path',true) in ('/rpc/academy_member_roles','/rpc/academy_set_member_role')"#,
    ),
    Projection::new(
        "academy_role_target",
        r#"select p.id,p.roles,profile.luminovia_user_id,
 nullif(current_setting('luminovia.academy_organisation',true),'')::uuid organisation_id,
 current_setting('luminovia.academy_role',true) role
 from private.academy_members p join public.profiles profile using(id)
 where current_setting('request.path',true)='/rpc/academy_set_member_role'
 and current_setting('luminovia.academy_role',true) in ('management','client','lecturer','participant')"#,
    ),
    Projection::new(
        "academy_licence_limits",
        r#"select licence.issued_at,licence.starts_at,licence.expires_at,licence.grace_until,
 (licence.terms #>> '{limits,seat_count}')::bigint seat_limit,
 (licence.terms #>> '{limits,storage_bytes}')::bigint storage_limit,
 (licence.terms #>> '{limits,api_requests_per_minute}')::bigint api_requests_per_minute,
 null::bigint storage_used
 from private.installation_identity pin
 join private.installation_verified_licence licence using(installation_id)
 cross join private.academy_actor a
 where pin.singleton and a.admin and current_setting('request.path',true)='/rpc/academy_licence_receipt'"#,
    ),
    Projection::new(
        "academy_seat_facts",
        seat_facts!(
            r#"select pin.installation_id,a.member_id,(licence.terms #>> '{limits,seat_count}')::bigint seat_limit
 from private.installation_identity pin
 join private.installation_verified_licence licence using(installation_id)
 cross join private.academy_actor a
 where pin.singleton and (
  (a.administrator and statement_timestamp()<a.expires_at and current_setting('request.path',true) in ('/rpc/reserve_academy_account','/rpc/academy_reserve_invitation_delivery_retry')) or
  (a.admin and current_setting('request.path',true)='/rpc/academy_licence_receipt') or
  (a.administrator and current_setting('request.path',true)='/rpc/academy_set_member_active'
   and statement_timestamp()<a.expires_at and exists(select from private.academy_members)))"#
        ),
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
        "academy_stored_sizes",
        "select v.size_bytes::bigint size_bytes from public.document_versions v where exists(select from private.academy_licence_limits)",
    ),
    Projection::new(
        "academy_archive_start",
        r#"select r.id,first_slot.starts_at from private.academy_archive_courses r
 cross join lateral (select s.starts_at from public.course_sessions s where s.course_run_id=r.id order by s.starts_at limit 1) first_slot"#,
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
     current_setting('request.path',true) in ('/rpc/academy_draft_schedule','/rpc/academy_publish_course',
        '/rpc/academy_set_course_capacity','/rpc/academy_save_draft_schedule')
     or (a.jobs and current_setting('request.path',true) in ('/rpc/academy_course_instructor_candidates',
       '/rpc/academy_assign_course_instructor','/rpc/academy_release_course_instructor')))))"#,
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
 where current_setting('request.path',true) in ('/rpc/academy_course_publication','/rpc/academy_draft_schedule',
    '/rpc/academy_save_draft_schedule')"#,
    ),
    Projection::new(
        "academy_draft_slots",
        r#"select s.id,s.starts_at,s.ends_at from private.academy_target_draft d
 join public.course_sessions s on s.course_run_id=d.id
 where not (d.published or d.has_jobs or d.has_enrolments or d.has_attendance)
 and current_setting('request.path',true) in ('/rpc/academy_draft_schedule','/rpc/academy_save_draft_schedule')"#,
    ),
    Projection::new(
        "academy_publication_rows",
        r#"with target as materialized (
 select id,organisation_id from private.academy_target_course
 where current_setting('request.path',true)='/rpc/academy_publish_course'
 )
 select 'target'::text kind from target
 union all (select 'session' from target r join public.course_sessions s on s.course_run_id=r.id limit 1)
 union all (select 'instructor' from target r
   join private.academy_course_instructors i on i.course_id=r.id and i.released_at is null
   join public.job_claims c on c.id=i.claim_id and c.lecturer_id=i.instructor_id and c.status='confirmed'
   join public.jobs j on j.id=c.job_id and j.course_run_id=r.id
   join public.profiles p on p.id=i.instructor_id and p.active
   join public.user_roles u on u.user_id=p.id and u.role in ('lecturer','senior_lecturer')
   where not exists(select from private.company_lecturer_blocks b
     where b.organisation_id=r.organisation_id and b.lecturer_id=p.id and b.blocked)
   limit 1)"#,
    ),
    Projection::new(
        "academy_capacity_rows",
        r#"select true occupied from private.academy_target_course r
 join public.course_enrolments e on e.course_run_id=r.id and e.status in ('enrolled','completed')
 where current_setting('request.path',true)='/rpc/academy_set_course_capacity'"#,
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
        "academy_staff_target",
        r#"select r.*,a.id actor_id,a.member_id instructor_id,t.title,o.name company_name,
 nullif(current_setting('luminovia.academy_claim',true),'')::uuid claim_id,
 nullif(current_setting('luminovia.academy_position',true),'')::uuid position_id,
 nullif(current_setting('luminovia.academy_request',true),'')::uuid request_id
 from private.academy_target_course r join public.course_runs run using(id)
 join public.course_templates t on t.id=run.template_id join public.organisations o on o.id=r.organisation_id
 cross join private.academy_actor a
 where a.jobs and current_setting('request.path',true) in ('/rpc/academy_assign_course_instructor','/rpc/academy_release_course_instructor')"#,
    ),
    Projection::new(
        "academy_staff_link",
        r#"select i.course_id,i.instructor_id,i.claim_id,c.job_id,c.status,i.released_at
 from private.academy_staff_target t join private.academy_course_instructors i on i.course_id=t.id
 join public.job_claims c on c.id=i.claim_id and c.lecturer_id=i.instructor_id
 join public.jobs j on j.id=c.job_id and j.course_run_id=t.id
 where (current_setting('request.path',true)='/rpc/academy_release_course_instructor' and i.claim_id=t.claim_id)
 or (current_setting('request.path',true)='/rpc/academy_assign_course_instructor' and i.instructor_id=t.instructor_id)"#,
    ),
    Projection::new(
        "academy_staff_profile",
        r#"select p.id,p.active,exists(select from public.user_roles u where u.user_id=p.id
 and u.role in ('lecturer','senior_lecturer')) teacher,
 exists(select from private.company_lecturer_blocks b
 where b.organisation_id=t.organisation_id and b.lecturer_id=p.id and b.blocked) blocked
 from private.academy_staff_target t join public.profiles p on p.id=t.instructor_id"#,
    ),
    Projection::new(
        "academy_staff_slots",
        r#"select s.id,s.starts_at,s.ends_at from private.academy_staff_target t
 join public.course_sessions s on s.course_run_id=t.id
 where current_setting('request.path',true)='/rpc/academy_assign_course_instructor'"#,
    ),
    Projection::new(
        "academy_staff_boundaries",
        // Only the fixed ordering query can read this projection. Restrict
        // private windows to the span of the locked course. The caller gets
        // neither timestamps nor the kind, source ID or title of a busy slot.
        r#"with slots as materialized (
 select starts_at,ends_at from private.academy_staff_slots
 ), bounds as (
 select (select starts_at from slots order by starts_at limit 1) lo,
        (select ends_at from slots order by ends_at desc limit 1) hi
 ), windows as (
 select true course_slot,starts_at,ends_at from slots
 union all
 select false,a.starts_at,a.ends_at from private.academy_staff_target t
 join public.assignment_sessions a on a.lecturer_id=t.instructor_id cross join bounds b
 where a.released_at is null and a.starts_at<b.hi and a.ends_at>b.lo
 union all
 select false,e.starts_at,e.ends_at from private.academy_staff_target t
 join public.personal_events e on e.user_id=t.instructor_id cross join bounds b
 where e.starts_at<b.hi and e.ends_at>b.lo
 union all
 select false,a.starts_at,a.ends_at from private.academy_staff_target t
 join public.lecturer_availability a on a.user_id=t.instructor_id cross join bounds b
 where a.kind='unavailable' and a.starts_at<b.hi and a.ends_at>b.lo
 )
 select w.course_slot,e.opening,e.boundary_at from windows w
 cross join lateral (values (true,w.starts_at),(false,w.ends_at)) e(opening,boundary_at)
 where w.starts_at<>w.ends_at and current_query() collate "C"=$boundary$__ORDERED_BOUNDARIES__$boundary$"#,
    ),
    Projection::new(
        "academy_assignment_previous",
        r#"select i.course_id,i.instructor_id,i.claim_id,c.status
 from private.academy_staff_target t join private.academy_course_instructors i
   on i.assigned_by=t.actor_id and i.request_id=t.request_id
 join public.job_claims c on c.id=i.claim_id
 where current_setting('request.path',true)='/rpc/academy_assign_course_instructor'"#,
    ),
    Projection::new(
        "academy_assignment_other_request",
        r#"select c.id from private.academy_staff_target t join public.job_claims c
   on c.lecturer_id=t.instructor_id and c.idempotency_key=t.request_id
 where current_setting('request.path',true)='/rpc/academy_assign_course_instructor'"#,
    ),
    Projection::new(
        "academy_staff_chat_facts",
        r#"with target as materialized (
 select id,instructor_id from private.academy_staff_target
 where current_setting('request.path',true)='/rpc/academy_release_course_instructor'
 )
 select 'target'::text kind from target
 union all (select 'assignment' from target t join public.jobs j on j.course_run_id=t.id
   join public.job_claims c on c.job_id=j.id and c.lecturer_id=t.instructor_id and c.status='confirmed' limit 1)
 union all (select 'enrolment' from target t join public.course_enrolments e
   on e.course_run_id=t.id and e.user_id=t.instructor_id and e.status in ('enrolled','completed') limit 1)"#,
    ),
    Projection::new(
        "academy_reporting_course",
        r#"select r.id,r.organisation_id,a.courses manager
 from private.academy_actor a join public.course_runs r on r.id=a.course_id and r.archived_at is null
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 where current_setting('request.path',true)='/rpc/academy_course_participation_report'
 and not exists(select from private.installation_verified_licence v join private.academy_course_access x using(installation_id)
    where x.release_commit=v.terms->>'release_commit' and v.terms->'modules'='["lms-standard"]'::jsonb)
 and (
   a.courses
   or (a.client and exists(select from public.client_organisation_memberships m
      where m.organisation_id=o.id and m.user_id=a.id and m.removed_at is null))
   or (a.teacher and not exists(select from private.company_lecturer_blocks b
       where b.organisation_id=o.id and b.lecturer_id=a.id and b.blocked)
       and exists(select from private.academy_course_instructors i
       join public.job_claims c on c.id=i.claim_id and c.lecturer_id=a.id and c.status='confirmed'
       join public.jobs j on j.id=c.job_id and j.course_run_id=r.id
       where i.course_id=r.id and i.instructor_id=a.id and i.released_at is null))
 )"#,
    ),
    Projection::new(
        "academy_reporting_people",
        r#"select e.user_id,e.status,p.display_name,p.luminovia_user_id
 from private.academy_reporting_course r
 join public.course_enrolments e on e.course_run_id=r.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id
 where r.manager or (p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
   and exists(select from private.company_participant_memberships m where m.user_id=p.id
     and m.organisation_id=r.organisation_id and m.status='active'))"#,
    ),
    Projection::new(
        "academy_reporting_attendance",
        r#"select a.user_id,a.register_status,a.state from private.academy_reporting_course r
 join public.course_sessions s on s.course_run_id=r.id
 join private.course_attendance a on a.session_id=s.id
 join private.academy_reporting_people p on p.user_id=a.user_id"#,
    ),
    Projection::new(
        "academy_reporting_completion",
        r#"select c.user_id,c.revoked_at from private.academy_reporting_course r
 join private.course_completion_records c on c.run_id=r.id
 join private.academy_reporting_people p on p.user_id=c.user_id"#,
    ),
    Projection::new(
        "academy_reporting_sessions",
        r#"select s.id from private.academy_reporting_course r
 join public.course_sessions s on s.course_run_id=r.id"#,
    ),
    Projection::new(
        "academy_chat_course",
        r#"select r.id,o.id organisation_id,t.title,a.id actor_id,i.edition,
 case when i.edition='internal' then i.enabled and exists(select from private.company_premium_settings p
     where p.organisation_id=o.id and p.enabled and p.activation)
 else not exists(select from private.installation_verified_licence v join private.academy_course_access x using(installation_id)
    where x.release_commit=v.terms->>'release_commit' and v.terms->'modules'='["lms-standard"]'::jsonb) end premium
 from public.course_runs r join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 join public.course_templates t on t.id=r.template_id cross join private.reader_identity a
 cross join private.reader_installation i
 where r.archived_at is null and r.id=nullif(current_setting('luminovia.academy_course',true),'')::uuid
 and a.operational and exists(select from private.reader_grants where permission='courses.manage')
 and current_setting('request.path',true)='/rpc/academy_ensure_course_chat'
 and (i.edition='internal' or (i.licensed_release=i.installed_release
     and statement_timestamp()>=i.starts_at and statement_timestamp()<i.expires_at))"#,
    ),
    Projection::new(
        "academy_chat_seed",
        r#"select e.user_id from private.academy_chat_course r
 join public.course_enrolments e on e.course_run_id=r.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id and p.active
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=r.organisation_id and m.status='active'
 where exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 union
 select c.lecturer_id from private.academy_chat_course r
 join public.jobs j on j.course_run_id=r.id join public.job_claims c on c.job_id=j.id and c.status='confirmed'
 join public.profiles p on p.id=c.lecturer_id and p.active
 where r.edition='internal'
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))
 and not exists(select from private.company_lecturer_blocks b
    where b.organisation_id=r.organisation_id and b.lecturer_id=p.id and b.blocked)
 union
 select h.instructor_id from private.academy_chat_course r
 join private.academy_course_instructors h on h.course_id=r.id and h.released_at is null
 join public.job_claims c on c.id=h.claim_id and c.status='confirmed'
 join public.profiles p on p.id=h.instructor_id and p.active
 where r.edition<>'internal'
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer','admin','owner','management'))"#,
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
        "current_setting('request.path',true) in ('/rpc/academy_create_organisation','/rpc/academy_set_management','/rpc/academy_set_member_active','/rpc/academy_set_member_role') and exists(select from private.academy_actor where administrator and statement_timestamp()<expires_at)",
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
    )?;
    c.install(
       "academy_course_lock_",
       "current_setting('request.path',true) in ('/rpc/academy_publish_course','/rpc/academy_set_course_capacity','/rpc/academy_save_draft_schedule','/rpc/academy_assign_course_instructor','/rpc/academy_release_course_instructor') and exists(select from private.academy_actor where courses and statement_timestamp()<expires_at)",
       &[
          ("installation","installation_id","private.installation_identity","singleton and edition<>'internal'","select,update(installation_id)"),
          ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
          ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
          ("run","id,published","public.course_runs","id in(select id from private.academy_target_course)","select,update(id)"),
          ("company","id","public.organisations","id in(select organisation_id from private.academy_target_course)","select,update(id)"),
          ("draft","run_id,learner_capacity,schedule_revision,last_schedule_digest","private.academy_course_draft_requests","run_id in(select id from private.academy_target_course)","select,update(run_id)"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and resource_id in(select id from private.academy_target_course)
             and (current_setting('request.path',true),action) in (
             ('/rpc/academy_publish_course','academy.course.published'),
             ('/rpc/academy_set_course_capacity','academy.course.capacity_updated'),
             ('/rpc/academy_save_draft_schedule','academy.course.schedule_updated'))","insert"),
       ],
    )?;
    c.install(
       "academy_publish_",
       "current_setting('request.path',true)='/rpc/academy_publish_course' and exists(select from private.academy_actor where courses and statement_timestamp()<expires_at)",
       &[
          ("run","id,published","public.course_runs","id in(select id from private.academy_target_course)","select,update(published)"),
       ],
    )?;
    c.install(
       "academy_capacity_",
       "current_setting('request.path',true) in ('/rpc/academy_publish_course','/rpc/academy_set_course_capacity') and exists(select from private.academy_actor where courses and statement_timestamp()<expires_at)",
       &[
          ("draft","run_id,learner_capacity","private.academy_course_draft_requests","run_id in(select id from private.academy_target_course)","select,update(learner_capacity)"),
       ],
    )?;
    c.install(
       "academy_schedule_",
       "current_setting('request.path',true)='/rpc/academy_save_draft_schedule' and exists(select from private.academy_actor where courses and statement_timestamp()<expires_at)",
       &[
          ("run","id,time_zone,delivery_type,venue","public.course_runs",
           "id in(select id from private.academy_target_draft where not (published or has_jobs or has_enrolments or has_attendance))","select,update(time_zone,delivery_type,venue)"),
          ("draft","run_id,schedule_revision,last_schedule_digest","private.academy_course_draft_requests",
           "run_id in(select id from private.academy_target_draft where not (published or has_jobs or has_enrolments or has_attendance))","select,update(schedule_revision,last_schedule_digest)"),
          ("slots","id,course_run_id,starts_at,ends_at","public.course_sessions",
           "course_run_id in(select id from private.academy_target_draft where not (published or has_jobs or has_enrolments or has_attendance))",
           "select,insert(course_run_id,starts_at,ends_at),update(starts_at,ends_at),delete"),
       ],
    )?;
    c.install(
       "academy_staff_",
       "exists(select from private.academy_staff_target)",
       &[
          ("teacher_lock","id,active","public.profiles","id in(select instructor_id from private.academy_staff_target)","select,update(id)"),
          ("position","id,course_run_id,title,customer_name,delivery_type,location,time_zone,status,capacity,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by","public.jobs",
           "(id,course_run_id) in(select position_id,id from private.academy_staff_target) and ((
              current_setting('request.path',true)='/rpc/academy_assign_course_instructor' and created_by=auth.uid())
              or (current_setting('request.path',true)='/rpc/academy_release_course_instructor' and id in(select job_id from private.academy_staff_link)))",
           "select,insert,update(capacity,status)"),
          ("claim","id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,status","public.job_claims",
           "(id,job_id,lecturer_id) in(select claim_id,position_id,instructor_id from private.academy_staff_target)
             and (current_setting('request.path',true)='/rpc/academy_assign_course_instructor'
                  or id in(select claim_id from private.academy_staff_link))",
           "select,insert,update(status)"),
          ("sessions","claim_id,lecturer_id,starts_at,ends_at,released_at","public.assignment_sessions",
           "(claim_id,lecturer_id) in(select claim_id,instructor_id from private.academy_staff_target)
            and exists(select from private.academy_staff_claim)","select,insert(claim_id,lecturer_id,starts_at,ends_at),update(released_at)"),
          ("allocation","course_id,instructor_id,claim_id,assigned_by,request_id,released_at","private.academy_course_instructors",
           "(course_id,instructor_id,claim_id) in(select id,instructor_id,claim_id from private.academy_staff_target)
            and exists(select from private.academy_staff_claim) and (current_setting('request.path',true)='/rpc/academy_release_course_instructor'
             or (assigned_by,request_id) in(select actor_id,request_id from private.academy_staff_target))",
           "select,insert(course_id,instructor_id,claim_id,assigned_by,request_id),update(released_at)"),
          ("room","id,kind,owner_id","public.chat_rooms",
           "exists(select from private.academy_staff_target t where (kind='participant_course' and course_run_id=t.id)
            or (current_setting('request.path',true)='/rpc/academy_release_course_instructor' and kind='lecturer_course' and job_id=t.position_id))",
           "select,update(owner_id)"),
          ("chat_members","room_id,user_id,joined_at,removed_at","public.chat_members",
           "room_id in(select id from private.academy_staff_room) and user_id in(select instructor_id from private.academy_staff_target)",
           "select,insert(room_id,user_id),update(joined_at,removed_at)"),
          ("chat_origins","room_id,user_id,manual,assignment,unknown","private.participant_chat_origins",
           "room_id in(select id from private.academy_staff_room where kind='participant_course')
            and user_id in(select instructor_id from private.academy_staff_target)",
           "select,insert(room_id,user_id,assignment,unknown),update(assignment,manual,unknown)"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "(actor_id,resource_id) in(select actor_id,claim_id from private.academy_staff_target)
            and exists(select from private.academy_staff_claim)
            and (current_setting('request.path',true),action) in (
             ('/rpc/academy_assign_course_instructor','academy.instructor.assigned'),
             ('/rpc/academy_release_course_instructor','academy.instructor.released'))","insert"),
       ],
    )?;
    c.install(
       "academy_assign_",
       "current_setting('request.path',true)='/rpc/academy_assign_course_instructor' and exists(select from private.academy_staff_target)",
       &[
          ("job_sessions","job_id,starts_at,ends_at","public.job_sessions",
           "job_id in(select id from private.academy_staff_position)","select,insert"),
       ],
    )?;
    c.install(
       "academy_release_",
       "current_setting('request.path',true)='/rpc/academy_release_course_instructor' and exists(select from private.academy_staff_target)",
       &[
          ("requests","actor_id,request_id,claim_id,reason","private.academy_instructor_release_requests",
           "(actor_id,request_id) in(select actor_id,request_id from private.academy_staff_target)","select,insert"),
       ],
    )?;
    c.install(
       "academy_activation_",
       "current_setting('request.path',true) in ('/rpc/academy_set_member_active','/rpc/academy_set_member_role') and exists(select from private.academy_actor where administrator and statement_timestamp()<expires_at)",
       &[
          ("seat","revision","private.academy_seat_revision","singleton","select,update(revision)"),
          ("member","id,active","public.profiles","current_setting('request.path',true)='/rpc/academy_set_member_active' and id in(select id from private.academy_members)","select,update(active)"),
          ("member_roles","role","public.user_roles","current_setting('request.path',true)='/rpc/academy_set_member_active' and user_id in(select id from private.academy_members)","select,update(role)"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and resource_id in(select id from private.academy_members)
            and current_setting('request.path',true)='/rpc/academy_set_member_active'
            and action in ('academy.account.reactivated','academy.account.suspended')","insert"),
       ],
    )?;
    c.install(
       "academy_chat_open_",
       "exists(select from private.academy_chat_course)",
       &[
          ("installation","installation_id","private.installation_identity",
           "singleton and edition<>'internal'","select,update(installation_id)"),
          ("run","id","public.course_runs","id in(select id from private.academy_chat_course)","select,update(id)"),
          ("organisation","id","public.organisations",
           "id in(select organisation_id from private.academy_chat_course)","select,update(id)"),
          ("platform","enabled","private.platform_lms_settings",
           "enabled and exists(select from private.academy_chat_course where edition='internal')","select,update(enabled)"),
          ("premium","organisation_id","private.company_premium_settings",
           "enabled and activation and organisation_id in(select organisation_id from private.academy_chat_course where edition='internal')",
           "select,update(organisation_id)"),
          ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
          ("room","id,kind,title,owner_id,course_run_id","public.chat_rooms",
           "kind='participant_course' and course_run_id in(select id from private.academy_chat_course)",
           "select,insert(kind,title,owner_id,course_run_id),update(id)"),
          ("members","room_id,user_id,removed_at","public.chat_members",
           "room_id in(select id from private.academy_chat_open_room)
            and (user_id=auth.uid() or user_id in(select user_id from private.academy_chat_seed))",
           "select,insert(room_id,user_id)"),
          ("origins","room_id,user_id,manual,assignment","private.participant_chat_origins",
           "room_id in(select id from private.academy_chat_open_room)
            and (user_id=auth.uid() or user_id in(select user_id from private.academy_chat_seed))",
           "insert"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and action='course.chat.opened' and resource_id in(select id from private.academy_chat_open_room)","insert"),
       ],
    )?;
    c.install(
       "academy_role_",
       "exists(select from private.academy_role_target)",
       &[
          ("organisation","id,archived_at","public.organisations",
           "id in(select organisation_id from private.academy_role_target where role in ('client','participant'))","select,update(id)"),
          ("member","id","public.profiles","id in(select id from private.academy_role_target)","select,update(id)"),
          ("role_lock","role","public.user_roles","user_id in(select id from private.academy_role_target)","select,update(role)"),
          ("assignment","user_id,role","public.user_roles","(user_id,role) in(select id,role from private.academy_role_target)","select,insert,delete"),
          ("client","user_id,organisation_id,removed_at","public.client_organisation_memberships",
           "(user_id,organisation_id) in(select id,organisation_id from private.academy_role_target where role='client')",
           "select,insert(user_id,organisation_id),update(removed_at)"),
          ("participant_link","id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at","private.company_participant_link_requests",
           "requested_by=auth.uid() and status='accepted' and (target_user_id,organisation_id) in(
            select id,organisation_id from private.academy_role_target where role='participant')",
           "select,insert(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)"),
          ("participant","organisation_id,user_id,status,link_request_id,invitation_id,invited_by,joined_at,removed_at,version","private.company_participant_memberships",
           "(user_id,organisation_id) in(select id,organisation_id from private.academy_role_target where role='participant')",
           "select,insert(organisation_id,user_id,status,link_request_id,invited_by,joined_at),update(status,link_request_id,invitation_id,invited_by,joined_at,removed_at,version)"),
          ("enrolments","course_run_id,user_id,status,updated_at","public.course_enrolments",
           "exists(select from private.academy_role_target t join public.course_runs r on r.organisation_id=t.organisation_id
               where t.role='participant' and r.id=course_run_id and t.id=user_id)","select,update(status,updated_at)"),
          ("delegation","user_id,enabled,version,updated_by,updated_at","private.academy_management_delegations",
           "user_id in(select id from private.academy_role_target where role in ('lecturer','management'))",
           "select,insert(user_id,enabled,version,updated_by),update(enabled,version,updated_by,updated_at)"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and action='academy.account.role_changed'
            and resource_id in(select id from private.academy_role_target)","insert"),
       ],
    )
}
