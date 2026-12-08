begin;

-- The template-first index cannot find a company's live runs directly.
create index course_runs_live_organisation on public.course_runs(organisation_id, id)
  where archived_at is null and organisation_id is not null;

-- Walk the actor's indexed relationships before evaluating current LMS access.
-- Rank authorised IDs using the first-session index, then assemble the details
-- for the existing 200-row response. The public invoker and its grants are unchanged.
create or replace function private.my_course_workspaces()
returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
declare
  actor uuid := auth.uid();
  manager boolean;
  edition text;
begin
  if not (private.actor_active() or private.participant_actor()) then
    raise exception 'Active account required' using errcode = '42501';
  end if;
  manager := private.has_permission('courses.manage');
  select identity.edition into edition from private.installation_identity identity;

  return (
    with scoped_ids as (
      select run.id
      from public.client_organisation_memberships membership
      join public.course_runs run on run.organisation_id = membership.organisation_id
      where not manager and membership.user_id = actor and membership.removed_at is null
        and run.archived_at is null and run.organisation_id is not null
      union
      select job.course_run_id
      from public.job_claims claim
      join public.jobs job on job.id = claim.job_id
      where not manager and claim.lecturer_id = actor and claim.status = 'confirmed'
        and job.course_run_id is not null
      union
      select enrolment.course_run_id
      from public.course_enrolments enrolment
      where not manager and enrolment.user_id = actor
        and enrolment.status in ('enrolled', 'completed')
    ), candidates as materialized (
      select run.id from public.course_runs run where manager and run.archived_at is null
      union all
      select id from scoped_ids
    ), selected as materialized (
      select run.id, (
        select session.starts_at from public.course_sessions session
        where session.course_run_id = run.id
        order by session.starts_at limit 1
      ) as starts_at
      from candidates
      join public.course_runs run on run.id = candidates.id
      where run.archived_at is null
        and (edition = 'internal' or private.course_lms_read_enabled(run.organisation_id))
        -- A relationship supplies a candidate only. Current company membership,
        -- teaching eligibility, learner membership and licence still govern access.
        and (manager or private.lms_client_has_organisation(run.organisation_id)
          or private.course_has_current_teacher(run.id) or (
            private.standard_lms_read_enabled(run.organisation_id)
            and private.active_company_participant(actor, run.organisation_id)
            and exists (
              select 1 from public.course_enrolments enrolment
              where enrolment.course_run_id = run.id and enrolment.user_id = actor
                and enrolment.status in ('enrolled', 'completed')
            )
          ))
      order by starts_at desc nulls last, run.id
      limit 200
    )
    select coalesce(jsonb_agg(to_jsonb(course) order by course.starts_at desc nulls last, course.id), '[]'::jsonb)
    from (
      select run.id, template.title, template.description, template.syllabus,
        run.time_zone, case when private.can_read_course_customer(run.id) then run.venue else '' end as venue,
        run.delivery_type,
        case when private.can_read_course_customer(run.id) then organisation.name end as organisation_name,
        schedule.next_start_at,
        private.course_lms_read_enabled(run.organisation_id) as lms_enabled,
        selected.starts_at, schedule.ends_at, schedule.session_count, schedule.elapsed_session_count,
        array(
          select instructor.display_name
          from (
            select distinct claim.lecturer_id
            from public.jobs job
            join public.job_claims claim on claim.job_id = job.id
            where job.course_run_id = run.id and claim.status = 'confirmed'
              and (edition = 'internal' or exists (
                select 1 from private.academy_course_instructors assignment
                where assignment.course_id = run.id and assignment.claim_id = claim.id
                  and assignment.instructor_id = claim.lecturer_id and assignment.released_at is null
              ))
          ) assigned
          join public.profiles instructor on instructor.id = assigned.lecturer_id and instructor.active
          order by instructor.display_name, instructor.id
        ) as instructor_names,
        private.standard_lms_read_enabled(run.organisation_id) and
          private.active_company_participant(actor, run.organisation_id) and exists (
            select 1 from public.course_enrolments enrolment
            where enrolment.course_run_id = run.id and enrolment.user_id = actor
              and enrolment.status in ('enrolled', 'completed')
          ) as participant
      from selected
      join public.course_runs run on run.id = selected.id
      join public.course_templates template on template.id = run.template_id
      left join public.organisations organisation on organisation.id = run.organisation_id
      cross join lateral (
        select min(session.starts_at) filter (where session.starts_at > statement_timestamp()) as next_start_at,
          max(session.ends_at) as ends_at,
          count(*) as session_count,
          count(*) filter (where session.ends_at <= statement_timestamp()) as elapsed_session_count
        from public.course_sessions session
        where session.course_run_id = run.id
      ) schedule
    ) course
  );
end;
$$;

commit;
