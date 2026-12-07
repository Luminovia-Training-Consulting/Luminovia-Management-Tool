begin;

-- Keep the existing course/role projection and whole-course totals. Apply the
-- chosen attendance condition to the authorised roster before taking a page.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.course_statistics(uuid,uuid)'::regprocedure);
  signature constant text := 'private.course_statistics(p_run_id uuid, p_after_user_id uuid)';
  lookup constant text := 'if not found then raise insufficient_privilege; end if;';
  old_page constant text := 'select * from requested where p_after_user_id is null or user_id > p_after_user_id';
  new_page constant text := $page$select * from requested
      where (p_after_user_id is null or user_id > p_after_user_id)
        and case p_attendance_filter
          when 'unmarked' then present + absent + excused < (select count(*) from elapsed)
          when 'absent' then absent > 0
          when 'excused' then excused > 0
          else true
        end$page$;
begin
  if cardinality(string_to_array(definition, signature)) <> 2
    or cardinality(string_to_array(definition, lookup)) <> 2
    or cardinality(string_to_array(definition, old_page)) <> 2 then
    raise exception 'Unexpected course statistics signature or projection';
  end if;
  definition := replace(definition, signature,
    'private.course_statistics_with_attendance_filter(p_run_id uuid, p_after_user_id uuid, p_attendance_filter text)');
  definition := replace(definition, lookup, lookup || $checks$
  if p_attendance_filter is null or p_attendance_filter not in ('all','unmarked','absent','excused') then
    raise invalid_parameter_value using message = 'Unknown attendance filter';
  end if;$checks$);
  execute replace(definition, old_page, new_page);
end;
$migration$;

create or replace function private.course_statistics(p_run_id uuid, p_after_user_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_statistics_with_attendance_filter(p_run_id, p_after_user_id, 'all');
$$;

create function public.course_statistics_with_attendance_filter(
  p_run_id uuid, p_attendance_filter text, p_after_user_id uuid default null
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_statistics_with_attendance_filter(p_run_id, p_after_user_id, p_attendance_filter);
$$;
revoke all on function private.course_statistics_with_attendance_filter(uuid,uuid,text),
  public.course_statistics_with_attendance_filter(uuid,text,uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.course_statistics_with_attendance_filter(uuid,uuid,text),
  public.course_statistics_with_attendance_filter(uuid,text,uuid) to authenticated;

notify pgrst, 'reload schema';
commit;
