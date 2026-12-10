-- Keep shared-course labels on the case projection without fetching every eligible assignment.
begin;

create function private.assignment_changes_overview(p_id uuid) returns jsonb
language sql stable security definer set search_path = '' as $$
  select coalesce(jsonb_agg(
    entry.value || jsonb_build_object('lecturer_name', lecturer.display_name)
    order by entry.ordinality), '[]'::jsonb)
  from jsonb_array_elements(private.assignment_changes(p_id)) with ordinality entry
  left join public.profiles lecturer
    on lecturer.id = (entry.value->>'lecturer_id')::uuid
    and entry.value->>'shared_schedule_only' = 'true'
    and entry.value->>'customer_view' = 'false';
$$;

revoke all on function private.assignment_changes_overview(uuid) from public, anon, authenticated, service_role;
grant execute on function private.assignment_changes_overview(uuid) to authenticated;

create or replace function public.assignment_changes(p_id uuid default null) returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.assignment_changes_overview(p_id);
$$;

notify pgrst, 'reload schema';
commit;
