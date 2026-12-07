begin;

-- Keep the role-scoped operational log free of file names, access keys,
-- contact details and lesson content. Its existing retention policy applies.
alter function private.admin_audit_actions() rename to admin_audit_actions_before_course_preparation_activity;
create function private.admin_audit_actions() returns text[]
language sql immutable set search_path = '' as $$
  select array(select distinct action from unnest(
    private.admin_audit_actions_before_course_preparation_activity() || array[
      'course.preparation.day_confirmed','course.preparation.access_confirmed',
      'course.preparation.access_reopened','course.teaching_outline_saved','course.no_exam_confirmed'
    ]) action order by action);
$$;
revoke all on function private.admin_audit_actions(),
  private.admin_audit_actions_before_course_preparation_activity() from public,anon,authenticated,service_role;

-- Write only after a real state change. A repeated confirmation or reopening
-- returns its existing receipt without producing duplicate activity.
do $migration$
declare
  def text;
  rule record;
begin
  for rule in select * from (values
    ('private.mark_course_day_prepared(uuid,date,text)', '  return p_day;', $action$
  if found then
    perform private.write_admin_activity(auth.uid(),'course.preparation.day_confirmed',p_run_id,'{}'::jsonb);
  end if;
  return p_day;$action$),
    ('private.set_course_access_prepared(uuid,text,boolean)', '  return p_run_id;', $action$
  if found then
    perform private.write_admin_activity(auth.uid(),
      case when p_prepared then 'course.preparation.access_confirmed' else 'course.preparation.access_reopened' end,
      p_run_id,'{}'::jsonb);
  end if;
  return p_run_id;$action$)
  ) as rules(signature,previous,replacement)
  loop
    def := pg_catalog.pg_get_functiondef(rule.signature::regprocedure);
    if cardinality(string_to_array(def,rule.previous))<>2 then
      raise exception 'Unexpected course preparation write definition: %',rule.signature;
    end if;
    execute replace(def,rule.previous,rule.replacement);
  end loop;
end;
$migration$;

-- Project recent existing outline/no-exam actions through the same metadata
-- filter used for future events. Its primary key makes the replay idempotent.
select private.project_administration_activity(e.id,e.actor_id,e.action,e.resource_id,e.details,e.created_at)
  from public.audit_events e where e.action in ('course.teaching_outline_saved','course.no_exam_confirmed')
    and e.created_at > statement_timestamp() - interval '720 hours';

commit;
