-- List only the currently accessible operational tasks linked by a course closeout review.
begin;

create function private.course_closeout_followups(
  p_before_at timestamptz, p_before_id uuid, p_limit integer
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare result jsonb;
begin
  if not private.has_permission('courses.manage')
      or (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  if p_limit is null or p_limit not between 1 and 100
      or (p_before_at is null) <> (p_before_id is null)
      or (p_before_at is not null and not isfinite(p_before_at)) then
    raise invalid_parameter_value;
  end if;

  with eligible as materialized (
    select task.id, task.title, template.title as course_title,
           task.state, task.due_at, task.time_zone, task.created_at
    from private.course_closeout_reviews review
    join public.course_runs run on run.id = review.course_run_id and run.archived_at is null
    join public.course_templates template on template.id = run.template_id
    cross join lateral jsonb_each_text(review.followups) reference(kind, id)
    join private.work_tasks task on task.id = reference.id::uuid
    where reference.kind in ('attendance', 'grade', 'submission')
      and task.state in ('open', 'doing')
      and private.course_lms_read_enabled(run.organisation_id)
      and private.can_read_work_task(task.id)
      and (p_before_at is null or (task.created_at, task.id) < (p_before_at, p_before_id))
    order by task.created_at desc, task.id desc
    limit p_limit + 1
  ), page as (
    select * from eligible order by created_at desc, id desc limit p_limit
  )
  select jsonb_build_object(
    'items', coalesce(jsonb_agg(to_jsonb(page) - 'created_at' order by created_at desc, id desc), '[]'::jsonb),
    'next_cursor', case when (select count(*) from eligible) > p_limit then (
      select jsonb_build_object('at', last.created_at, 'id', last.id)
      from page last order by last.created_at, last.id limit 1
    ) end
  ) into result from page;
  return result;
end;
$$;

create function public.course_closeout_followups(
  p_before_at timestamptz default null, p_before_id uuid default null, p_limit integer default 30
) returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_closeout_followups(p_before_at, p_before_id, p_limit)
$$;

revoke all on function private.course_closeout_followups(timestamptz,uuid,integer),
  public.course_closeout_followups(timestamptz,uuid,integer) from public, anon, authenticated, service_role;
grant execute on function private.course_closeout_followups(timestamptz,uuid,integer),
  public.course_closeout_followups(timestamptz,uuid,integer) to authenticated;

notify pgrst, 'reload schema';
commit;
