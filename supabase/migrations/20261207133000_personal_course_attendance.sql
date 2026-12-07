begin;

-- Keep existing course/installation access and disclosure checks upstream.
alter function private.course_workspace_with_meeting_link(uuid) rename to course_workspace_before_personal_register;
revoke all on function private.course_workspace_before_personal_register(uuid) from public, anon, authenticated, service_role;

create function private.course_workspace_with_meeting_link(p_run_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  workspace jsonb := private.course_workspace_before_personal_register(p_run_id);
  sessions jsonb;
begin
  if (workspace#>>'{access,learner}')::boolean is true and exists (
    select 1 from public.course_enrolments enrolment
    where enrolment.course_run_id = p_run_id and enrolment.user_id = auth.uid()
      and enrolment.status in ('enrolled','completed')
  ) then
    select coalesce(jsonb_agg(item.value || jsonb_build_object(
      'attendance', own.state, 'minutes', own.minutes, 'version', coalesce(own.version,0),
      'personal_register_status', own.register_status
    ) order by item.ordinal), '[]'::jsonb) into sessions
    from jsonb_array_elements(workspace->'sessions') with ordinality item(value,ordinal)
    join public.course_sessions s on s.id = (item.value->>'id')::uuid and s.course_run_id = p_run_id
    left join private.course_attendance own on own.session_id = s.id and own.user_id = auth.uid();
    workspace := jsonb_set(workspace, '{sessions}', sessions);
  end if;
  return workspace;
end
$$;
revoke all on function private.course_workspace_with_meeting_link(uuid) from public, anon, authenticated, service_role;
grant execute on function private.course_workspace_with_meeting_link(uuid) to authenticated;
commit;
