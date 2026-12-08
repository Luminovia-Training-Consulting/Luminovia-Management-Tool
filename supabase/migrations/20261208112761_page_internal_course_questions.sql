begin;

create index course_questions_course_page on private.course_questions (run_id, created_at desc, id desc);

create function private.course_questions(
  p_run_id uuid, p_after_at timestamptz default null, p_after_id uuid default null,
  p_question_id uuid default null
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  context jsonb;
  page_size constant integer := 50;
  result jsonb;
begin
  if (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  context := private.course_workspace_context(p_run_id);
  if (context->>'lms_enabled')::boolean is not true
     or ((context->>'staff')::boolean is not true and (context->>'learner')::boolean is not true) then
    raise insufficient_privilege;
  end if;
  if (p_after_at is null) <> (p_after_id is null)
     or (p_after_at is not null and (not isfinite(p_after_at) or p_question_id is not null)) then
    raise invalid_parameter_value using message = 'Invalid course question page';
  end if;
  with visible as materialized (
    select question.id, question.created_at, question.body, question.answer, question.version
    from private.course_questions question
    where question.run_id = p_run_id
      and (p_question_id is null or question.id = p_question_id)
      and (p_after_at is null or (question.created_at, question.id) < (p_after_at, p_after_id))
    order by question.created_at desc, question.id desc
    limit page_size + 1
  ), page as materialized (
    select * from visible order by created_at desc, id desc limit page_size
  )
  select jsonb_build_object(
    'can_answer', (context->>'staff')::boolean,
    'items', coalesce(jsonb_agg(to_jsonb(page) order by page.created_at desc, page.id desc), '[]'::jsonb),
    'next_cursor', case when (select count(*) from visible) > page_size then (
      select jsonb_build_object('at', created_at, 'id', id) from page order by created_at, id limit 1
    ) end
  ) into result from page;
  return result;
end;
$$;

create function public.course_questions(
  p_run_id uuid, p_after_at timestamptz default null, p_after_id uuid default null,
  p_question_id uuid default null
) returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_questions(p_run_id, p_after_at, p_after_id, p_question_id);
$$;
revoke all on function private.course_questions(uuid,timestamptz,uuid,uuid),
  public.course_questions(uuid,timestamptz,uuid,uuid) from public, anon, authenticated, service_role;
grant execute on function private.course_questions(uuid,timestamptz,uuid,uuid),
  public.course_questions(uuid,timestamptz,uuid,uuid) to authenticated;

-- Keep the compatibility field in both workspace responses. Only the internal
-- browser uses the new separately paginated response.
do $migration$
declare
  workspace text := pg_catalog.pg_get_functiondef('private.course_workspace_before_premium(uuid)'::regprocedure);
  notice text := pg_catalog.pg_get_functiondef('private.course_notification_target(text,uuid)'::regprocedure);
  questions constant text := $old$(select coalesce(jsonb_agg(jsonb_build_object('id',q.id,'body',q.body,'answer',q.answer,'version',q.version,'mine',q.author_id=auth.uid()) order by q.created_at),'[]') from private.course_questions q where q.run_id=r.id and ((c->>'staff')::boolean or (c->>'learner')::boolean))$old$;
  course_path constant text := $old$'href', '/courses/' || run_id || '/workspace'$old$;
begin
  if cardinality(string_to_array(workspace, questions)) <> 2
     or cardinality(string_to_array(notice, course_path)) <> 2 then
    raise exception 'Unexpected course question workspace or notification projection';
  end if;
  execute replace(workspace, questions,
    $before$case when include_legacy_attendance or (select edition from private.installation_identity) <> 'internal' then $before$
    || questions || $after$ else '[]'::jsonb end$after$);
  execute replace(notice, course_path, course_path || $link$ || case when p_kind in ('course_question', 'course_answer')
      then '?question=' || p_resource || '#course-learning' else '' end$link$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
