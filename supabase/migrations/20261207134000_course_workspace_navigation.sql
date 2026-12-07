begin;

create function private.course_workspace_navigation(p_run_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  context jsonb;
  premium boolean;
  last_end timestamptz;
  exam_required boolean;
begin
  if (select edition from private.installation_identity) is distinct from 'internal' then
    raise exception 'Internal course unavailable' using errcode = '42501';
  end if;
  context := private.course_workspace_context_for_package(p_run_id, true);
  premium := (context->>'lms_enabled')::boolean;

  select max(session.ends_at) into last_end
  from public.course_sessions session where session.course_run_id = p_run_id;
  if premium then
    select settings.required into exam_required
    from private.course_exam_settings settings where settings.run_id = p_run_id;
  end if;

  return jsonb_build_object(
    'access', jsonb_build_object(
      'manager', context->'manager',
      'teacher', context->'teacher',
      'learner', context->'learner',
      'client', context->'client',
      'staff', context->'staff'
    ),
    'lms_enabled', premium,
    'ended', coalesce(last_end < now(), false),
    'has_sessions', last_end is not null,
    'exam_required', coalesce(exam_required, false)
  );
end;
$$;

create function public.course_workspace_navigation(p_run_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_workspace_navigation(p_run_id);
$$;
revoke all on function private.course_workspace_navigation(uuid),
  public.course_workspace_navigation(uuid) from public, anon, authenticated, service_role;
grant execute on function private.course_workspace_navigation(uuid),
  public.course_workspace_navigation(uuid) to authenticated;

-- Participant-only accounts can read the exact public endpoint. The RPC
-- independently checks their current course membership and installation.
alter function private.require_portal_access() rename to require_portal_access_before_workspace_navigation;
create function private.require_portal_access()
returns void language plpgsql stable security definer set search_path = '' as $$
declare
  headers jsonb := coalesce(nullif(current_setting('request.headers', true), ''), '{}')::jsonb;
begin
  if current_setting('request.path', true) = '/rpc/course_workspace_navigation'
     and current_setting('request.method', true) in ('GET', 'HEAD', 'POST')
     and coalesce(headers->>'accept-profile', 'public') = 'public'
     and coalesce(headers->>'content-profile', 'public') = 'public'
     and private.participant_actor() then return; end if;
  perform private.require_portal_access_before_workspace_navigation();
end;
$$;
revoke all on function private.require_portal_access_before_workspace_navigation(),
  private.require_portal_access() from public, anon, authenticated, service_role;
grant execute on function private.require_portal_access() to authenticated;

commit;
