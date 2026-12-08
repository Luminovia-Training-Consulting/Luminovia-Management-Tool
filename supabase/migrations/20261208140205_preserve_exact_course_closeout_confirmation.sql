begin;

-- The token includes timestamps from the exception list. A request timezone
-- cannot change which evidence was reviewed for the same course.
alter function private.course_closeout(uuid) set timezone to 'UTC';

do $migration$
declare
  definition text;
  anchor text;
begin
  definition := pg_get_functiondef('private.course_closeout(uuid)'::regprocedure);
  anchor := $old$    'review_token', md5(jsonb_build_array($old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected course closeout review token';
  end if;
  definition := replace(definition, anchor, $new$    'review_token', coalesce(saved.review_token, md5(jsonb_build_array($new$);
  anchor := $old$      issues
    )::text),$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected course closeout evidence hash';
  end if;
  execute replace(definition, anchor, $new$      issues
    )::text)),$new$);

  definition := pg_get_functiondef('private.confirm_course_closeout(uuid,text,jsonb)'::regprocedure);
  anchor := $old$  saved private.course_closeout_reviews;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected course closeout receipt variable';
  end if;
  definition := replace(definition, anchor, anchor || E'\n  requested_assignees jsonb;\n  recorded_assignees jsonb;');

  anchor := $old$  if found then
    if saved.review_token = p_review_token then return private.course_closeout(p_course_run_id); end if;
    raise exception 'This course closeout is already confirmed' using errcode = '40001';
  end if;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected course closeout receipt retry';
  end if;
  execute replace(definition, anchor, $new$  if found then
    -- Every follow-up already saves its immutable creation payload, including
    -- on older installations. A later reassignment changes the current task.
    if saved.review_token = p_review_token and saved.reviewed_by = auth.uid()
      and jsonb_typeof(p_assignees) = 'object'
      and not exists (
        select 1 from jsonb_each(case when jsonb_typeof(p_assignees) = 'object' then p_assignees else '{}'::jsonb end) pair
        where jsonb_typeof(pair.value) is distinct from 'string'
          or (pair.value #>> '{}') !~* '^[a-f0-9]{8}(-[a-f0-9]{4}){3}-[a-f0-9]{12}$'
      ) then
      select coalesce(jsonb_object_agg(pair.key, (pair.value #>> '{}')::uuid), '{}'::jsonb)
        into requested_assignees from jsonb_each(p_assignees) pair;
      select coalesce(jsonb_object_agg(pair.key, task.request_payload->'assignee_id'), '{}'::jsonb)
        into recorded_assignees
      from jsonb_each_text(saved.followups) pair
      left join private.work_tasks task on task.id = pair.value::uuid;
      if recorded_assignees = requested_assignees then
        return private.course_closeout(p_course_run_id);
      end if;
    end if;
    raise exception 'This course closeout is already confirmed' using errcode = '40001';
  end if;$new$);
end;
$migration$;

commit;
