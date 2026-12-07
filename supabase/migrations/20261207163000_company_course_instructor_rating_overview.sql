begin;

-- This report has one mandatory tenant scope, including for management. Only
-- confirmed instructors and structured ratings for that tenant's completed
-- courses contribute to it. Individual feedback stays on the course.
create function private.course_instructor_rating_overview(p_organisation_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if p_organisation_id is null or not private.actor_active() or not (
    private.has_permission('courses.manage') or private.client_has_organisation(p_organisation_id)
  ) or not exists (
    select 1 from public.organisations organisation
    where organisation.id = p_organisation_id and organisation.archived_at is null
      and private.course_lms_read_enabled(organisation.id)
      and not private.deletion_row_fenced('public.organisations', to_jsonb(organisation))
  ) then raise insufficient_privilege; end if;

  return (
    with eligible_courses as materialized (
      select run.id
      from public.course_runs run
      where run.organisation_id = p_organisation_id and run.archived_at is null
        and not private.deletion_row_fenced('public.course_runs', to_jsonb(run))
        and private.course_evaluation_completed(run.id)
    ), allocations as (
      select distinct course.id as run_id, claim.lecturer_id
      from eligible_courses course
      join public.jobs job on job.course_run_id = course.id
      join public.job_claims claim on claim.job_id = job.id and claim.status = 'confirmed'
      where private.course_has_current_teacher(course.id, claim.lecturer_id)
    ), ratings as (
      select allocation.lecturer_id, avg(evaluation.score) as average_score,
        count(evaluation.score) as rating_count
      from allocations allocation
      left join private.course_evaluations evaluation
        on evaluation.run_id = allocation.run_id and evaluation.subject_id = allocation.lecturer_id
        and evaluation.subject_kind = 'lecturer' and evaluation.rater_role in ('learner', 'company')
      group by allocation.lecturer_id
    )
    select coalesce(jsonb_agg(
      jsonb_build_object(
        'lecturer_id', ratings.lecturer_id,
        'lecturer_name', lecturer.display_name,
        'average_score', ratings.average_score,
        'rating_count', ratings.rating_count
      ) order by lecturer.display_name, ratings.lecturer_id
    ), '[]'::jsonb)
    from ratings join public.profiles lecturer on lecturer.id = ratings.lecturer_id
  );
end;
$$;

create function public.course_instructor_rating_overview(p_organisation_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_instructor_rating_overview(p_organisation_id);
$$;

revoke all on function private.course_instructor_rating_overview(uuid),
  public.course_instructor_rating_overview(uuid) from public, anon, authenticated, service_role;
grant execute on function private.course_instructor_rating_overview(uuid),
  public.course_instructor_rating_overview(uuid) to authenticated;

do $migration$
declare
  source text := pg_get_functiondef('private.require_academy_course_access()'::regprocedure);
  anchor constant text := '''/rpc/learning_analytics_report''';
begin
  if cardinality(string_to_array(source, anchor)) <> 2 then
    raise exception 'Expected one dedicated learning analytics route';
  end if;
  execute replace(source, anchor, anchor || ', ''/rpc/course_instructor_rating_overview''');
end;
$migration$;

notify pgrst, 'reload schema';
commit;
