begin;

-- Use the same current instructor names for display and text search.
create function private.course_catalogue_instructors(p_run uuid, p_edition text)
returns text[] language sql stable security invoker set search_path = ''
as $$
  select array(
    select instructor.display_name
    from (
      select distinct claim.lecturer_id
      from public.jobs job
      join public.job_claims claim on claim.job_id = job.id
      where job.course_run_id = p_run and claim.status = 'confirmed'
        and (p_edition = 'internal' or exists (
          select 1 from private.academy_course_instructors assignment
          where assignment.course_id = p_run and assignment.claim_id = claim.id
            and assignment.instructor_id = claim.lecturer_id and assignment.released_at is null
        ))
    ) assigned
    join public.profiles instructor on instructor.id = assigned.lecturer_id and instructor.active
    order by instructor.display_name, instructor.id
  );
$$;
revoke all on function private.course_catalogue_instructors(uuid, text) from public, anon, authenticated;

create function private.course_workspace_catalogue(
  p_after_starts_at timestamptz, p_after_id uuid, p_search text, p_compact boolean
)
returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
declare
  actor uuid := auth.uid();
  manager boolean;
  edition text;
  page_size integer := case when p_compact then 40 else 200 end;
  needle text := nullif(lower(btrim(p_search)), '');
begin
  if not (private.actor_active() or private.participant_actor()) then
    raise exception 'Active account required' using errcode = '42501';
  end if;
  if p_after_starts_at is not null and (p_after_id is null or not isfinite(p_after_starts_at)) then
    raise invalid_parameter_value using message = 'Invalid course catalogue cursor';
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
    ), eligible as materialized (
      select run.id, (
        select session.starts_at from public.course_sessions session
        where session.course_run_id = run.id
        order by session.starts_at limit 1
      ) as starts_at
      from candidates
      join public.course_runs run on run.id = candidates.id
      where run.archived_at is null
        and (edition = 'internal' or private.standard_lms_read_enabled(run.organisation_id))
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
        and case when needle is null then true else (
          exists (
            select 1 from public.course_templates template
            where template.id = run.template_id and strpos(lower(template.title), needle) > 0
          ) or exists (
            select 1 from public.organisations organisation
            where organisation.id = run.organisation_id and strpos(lower(organisation.name), needle) > 0
              and private.can_read_course_customer(run.id)
          ) or exists (
            select 1 from unnest(private.course_catalogue_instructors(run.id, edition)) as instructor(name)
            where strpos(lower(instructor.name), needle) > 0
          )
        ) end
    ), bounded as materialized (
      select candidate.* from eligible candidate
      where p_after_id is null or case when p_after_starts_at is null then
        candidate.starts_at is null and candidate.id > p_after_id
      else candidate.starts_at < p_after_starts_at or candidate.starts_at is null
        or (candidate.starts_at = p_after_starts_at and candidate.id > p_after_id)
      end
      order by candidate.starts_at desc nulls last, candidate.id
      limit page_size + case when p_compact then 1 else 0 end
    ), selected as materialized (
      select * from bounded order by starts_at desc nulls last, id limit page_size
    ), projected as (
      select case when p_compact then to_jsonb(course)
        - array['description','syllabus','venue','delivery_type','participant','next_start_at']
        else to_jsonb(course) end as item, course.starts_at, course.id
      from (
        select run.id, template.title, case when not p_compact then template.description end as description,
          case when not p_compact then template.syllabus end as syllabus, run.time_zone,
          case when not p_compact and private.can_read_course_customer(run.id) then run.venue else '' end as venue,
          case when not p_compact then run.delivery_type end as delivery_type,
          case when private.can_read_course_customer(run.id) then organisation.name end as organisation_name,
          schedule.next_start_at,
          private.course_lms_read_enabled(run.organisation_id) as lms_enabled,
          selected.starts_at, schedule.ends_at, schedule.session_count, schedule.elapsed_session_count,
          private.course_catalogue_instructors(run.id, edition) as instructor_names,
          case when not p_compact then private.standard_lms_read_enabled(run.organisation_id) and
            private.active_company_participant(actor, run.organisation_id) and exists (
              select 1 from public.course_enrolments enrolment
              where enrolment.course_run_id = run.id and enrolment.user_id = actor
                and enrolment.status in ('enrolled', 'completed')
            ) end as participant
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
    )
    select jsonb_build_object(
      'items', coalesce(jsonb_agg(item order by starts_at desc nulls last, id), '[]'::jsonb),
      'next_cursor', case when p_compact and (select count(*) > page_size from bounded) then (
        select jsonb_build_object('at', starts_at, 'id', id)
        from selected order by starts_at asc nulls first, id desc limit 1
      ) end
    ) from projected
  );
end;
$$;

-- Preserve the no-argument response used by existing course selectors and API clients.
create or replace function private.my_course_workspaces()
returns jsonb language sql stable security definer set search_path = ''
as $$ select private.course_workspace_catalogue(null, null, null, false) -> 'items'; $$;

-- The existing RPC path keeps its request-method, edition and licence policy.
create function public.my_course_workspaces(
  p_after_starts_at timestamptz, p_after_id uuid, p_search text
)
returns jsonb language sql stable security invoker set search_path = ''
as $$ select private.course_workspace_catalogue(p_after_starts_at, p_after_id, p_search, true); $$;

revoke all on function private.course_workspace_catalogue(timestamptz, uuid, text, boolean),
  public.my_course_workspaces(timestamptz, uuid, text) from public, anon, authenticated;
grant execute on function private.course_workspace_catalogue(timestamptz, uuid, text, boolean),
  public.my_course_workspaces(timestamptz, uuid, text) to authenticated;

commit;
