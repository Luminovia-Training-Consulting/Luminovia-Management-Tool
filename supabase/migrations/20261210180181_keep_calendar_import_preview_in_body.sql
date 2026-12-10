begin;

-- Batch titles and schedules belong in the JSON body so ordinary HTTP query
-- logs contain only the operation name. Direct SQL fixtures set no method.
create or replace function public.course_json_batch_existing(p_items jsonb) returns jsonb
language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method',true),'') not in ('','POST') then
    raise sqlstate 'PT405' using message = 'Course batch preview requires a JSON request body';
  end if;
  return private.course_json_batch_existing(p_items);
end;
$$;

notify pgrst, 'reload schema';
commit;
