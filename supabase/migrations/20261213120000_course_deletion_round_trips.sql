begin;

-- Keep each preview bound to its own target and authenticated operator.
-- A stale selection must not hide the review of its eligible neighbours.
create function public.preview_course_deletions(p_ids uuid[])
returns jsonb language plpgsql security invoker set search_path = '' as $$
declare
  target uuid;
  plans jsonb := '[]'::jsonb;
begin
  if coalesce(cardinality(p_ids),0) not between 1 and 10
     or cardinality(p_ids) <> (select count(distinct id) from unnest(p_ids) id)
  then raise exception 'Invalid course selection' using errcode = '22023'; end if;
  foreach target in array p_ids loop
    begin
      plans := plans || jsonb_build_array(public.deletion_preview('course_run', target));
    exception when insufficient_privilege or no_data_found then
      plans := plans || '[null]'::jsonb;
    end;
  end loop;
  return plans;
end;
$$;
revoke all on function public.preview_course_deletions(uuid[]) from public, anon, service_role;
grant execute on function public.preview_course_deletions(uuid[]) to authenticated;

-- One transaction replaces work, apply and completion round trips only for
-- courses with no external cleanup. Each phase still locks and checks its permit.
create function public._deletion_work_or_finish_course(p_operation_id uuid, p_permit_id uuid)
returns jsonb language plpgsql security invoker set search_path = '' as $$
declare
  manifest jsonb := private.deletion_work(p_operation_id, p_permit_id);
begin
  if manifest->>'kind' = 'course_run' and manifest->>'status' = 'pending'
      and manifest->'objects' = '[]'::jsonb and manifest->'auth_user_id' = 'null'::jsonb
      and manifest->'pending_uploads' = '0'::jsonb then
    perform private.deletion_apply(p_operation_id, p_permit_id);
    return manifest || private.deletion_complete(p_operation_id, p_permit_id, true, true);
  end if;
  return manifest;
end;
$$;
revoke all on function public._deletion_work_or_finish_course(uuid,uuid) from public, anon, authenticated;
grant execute on function public._deletion_work_or_finish_course(uuid,uuid) to service_role;

-- Drop redundant reviews and selector payloads on verified completion.
-- Keep minimal receipts and path fences to prevent replay and late uploads.
create index deletion_plans_target on private.deletion_plans(kind, target_id);
create index deletion_permits_operation on private.deletion_permits(operation_id);
create function private.clear_completed_deletion_review()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  delete from private.deletion_plans where kind = new.kind and target_id = new.target_id;
  new.scope := '[]'::jsonb;
  return new;
end;
$$;
revoke all on function private.clear_completed_deletion_review() from public, anon, authenticated, service_role;
create trigger clear_completed_deletion_review before update of status on private.deletion_operations
  for each row when (new.status = 'completed' and old.status <> 'completed')
  execute function private.clear_completed_deletion_review();

commit;
