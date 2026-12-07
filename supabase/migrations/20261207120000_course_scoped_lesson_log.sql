begin;

-- Keep the existing installation-wide list and add an exact course filter
-- before pagination. Both entry points apply exactly the same scope checks.
create function private.course_lesson_log_list(
  p_scope text, p_before_at timestamptz, p_before_id uuid, p_limit integer, p_course_run_id uuid
)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  result jsonb;
  rows_count integer;
begin
  if p_scope is null or p_scope not in ('own','management','customer')
    or p_limit is null or p_limit not between 1 and 50
    or ((p_before_at is null) <> (p_before_id is null))
    or (p_before_at is not null and not isfinite(p_before_at)) then
    raise exception 'Invalid lesson log page' using errcode = '22023';
  end if;
  if not private.actor_active()
    or (p_scope = 'own' and not private.lecturer_actor())
    or (p_scope = 'management' and not private.has_permission('courses.manage'))
    or (p_scope = 'customer' and not private.has_role(array['client'])) then
    raise insufficient_privilege using message = 'Lesson log access required';
  end if;

  select coalesce(jsonb_agg(page.item order by page.starts_at desc,page.id desc),'[]'::jsonb), count(*)
  into result, rows_count
  from (
    select session.id, session.starts_at, projection.item
    from public.assignment_sessions session
    join public.job_claims claim on claim.id = session.claim_id
    join public.jobs job on job.id = claim.job_id
    join public.course_runs run on run.id = job.course_run_id
    cross join lateral (select private.course_lesson_log_item(session.id, p_scope, false) as item) projection
    where session.ends_at <= statement_timestamp()
      and (p_course_run_id is null or run.id = p_course_run_id)
      and (p_before_at is null or (session.starts_at,session.id) < (p_before_at,p_before_id))
      and ((p_scope = 'own' and claim.lecturer_id = auth.uid()) or p_scope = 'management'
        or (p_scope = 'customer' and private.client_has_organisation(run.organisation_id)))
      and projection.item is not null
    order by session.starts_at desc, session.id desc
    limit p_limit + 1
  ) page;
  return jsonb_build_object(
    'items', case when rows_count > p_limit then result - p_limit else result end,
    'has_more', rows_count > p_limit
  );
end;
$$;

create or replace function private.course_lesson_log_list(
  p_scope text, p_before_at timestamptz, p_before_id uuid, p_limit integer
)
returns jsonb language sql stable set search_path = '' as $$
  select private.course_lesson_log_list(p_scope, p_before_at, p_before_id, p_limit, null);
$$;

-- An explicitly supplied course resolves this overload; requests for the
-- existing directory can continue to omit cursor fields as before.
create function public.course_lesson_log_list(
  p_scope text, p_before_at timestamptz, p_before_id uuid,
  p_limit integer, p_course_run_id uuid
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_lesson_log_list(p_scope, p_before_at, p_before_id, p_limit, p_course_run_id);
$$;

revoke all on function private.course_lesson_log_list(text,timestamptz,uuid,integer,uuid),
  public.course_lesson_log_list(text,timestamptz,uuid,integer,uuid)
from public, anon, authenticated, service_role;
grant execute on function private.course_lesson_log_list(text,timestamptz,uuid,integer,uuid),
  public.course_lesson_log_list(text,timestamptz,uuid,integer,uuid)
to authenticated;

notify pgrst, 'reload schema';
commit;
