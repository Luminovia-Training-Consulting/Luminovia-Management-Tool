begin;

-- A job still has its commercial lecturer conversation when LMS is paused.
-- Workspace and participant destinations follow the current installation gate.
create or replace function private.job_related_navigation(p_job_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  run_id uuid;
  course_id uuid;
  rooms jsonb;
  lms_available boolean;
begin
  select job.course_run_id into run_id
  from public.jobs job where job.id = p_job_id and private.can_read_job(job.id);
  if not found then raise insufficient_privilege using message = 'Job unavailable'; end if;

  lms_available := private.platform_lms_enabled();
  if run_id is not null and lms_available then
    begin
      perform private.course_workspace_context(run_id);
      course_id := run_id;
    exception when insufficient_privilege then
      course_id := null;
    end;
  end if;

  select coalesce(jsonb_agg(jsonb_build_object('id', room.id, 'kind', room.kind)
    order by room.kind, room.id), '[]'::jsonb) into rooms
  from public.chat_rooms room
  where (
    (room.kind = 'lecturer_course' and room.job_id = p_job_id)
    or (lms_available and room.kind = 'participant_course' and room.course_run_id = run_id)
  ) and private.can_access_chat_room(room.id);

  return jsonb_build_object('course_id', course_id, 'rooms', rooms);
end;
$$;

commit;
