begin;

-- Keep company statistics tied to this exact course and its current roster.
-- Aggregate recorded marks without materialising a row for every possible mark.
create function private.course_statistics(p_run_id uuid, p_after_user_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  context jsonb;
  organisation uuid;
  manager boolean;
  premium boolean;
  ratings jsonb := '[]'::jsonb;
  completed boolean;
begin
  if (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  context := private.course_workspace_context_for_package(p_run_id, true);
  manager := (context->>'manager')::boolean;
  premium := (context->>'lms_enabled')::boolean;
  if not (manager or (context->>'client')::boolean) then
    raise insufficient_privilege;
  end if;
  select run.organisation_id into organisation from public.course_runs run
  where run.id = p_run_id and not private.deletion_row_fenced('public.course_runs', to_jsonb(run));
  if not found then raise insufficient_privilege; end if;

  completed := private.course_evaluation_completed(p_run_id);
  if premium then
    select coalesce(jsonb_agg(to_jsonb(lecturer) order by lecturer.name, lecturer.id), '[]'::jsonb)
      into ratings
    from (
      select subject.subject_id as id, subject.label as name,
        count(evaluation.score) as count, avg(evaluation.score) as average
      from private.course_evaluation_subjects(p_run_id) subject
      left join private.course_evaluations evaluation
        on completed and evaluation.run_id = p_run_id
        and evaluation.subject_kind = 'lecturer' and evaluation.subject_id = subject.subject_id
      where subject.subject_kind = 'lecturer'
      group by subject.subject_id, subject.label
    ) lecturer;
  end if;

  return (
    with participants as materialized (
      select enrolment.user_id, profile.display_name as name
      from public.course_enrolments enrolment
      join public.profiles profile on profile.id = enrolment.user_id
      where enrolment.course_run_id = p_run_id and enrolment.status in ('enrolled','completed')
        and (manager or private.active_company_participant(enrolment.user_id, organisation))
    ), elapsed as materialized (
      select id from public.course_sessions
      where course_run_id = p_run_id and ends_at <= statement_timestamp()
    ), marks as (
      select attendance.user_id,
        coalesce(attendance.register_status, case attendance.state
          when 'attended' then 'present' when 'absent' then 'absent' end) as status
      from elapsed session
      join private.course_attendance attendance on attendance.session_id = session.id
      join participants participant on participant.user_id = attendance.user_id
    ), by_participant as (
      select user_id, count(*) filter (where status = 'present') as present,
        count(*) filter (where status = 'absent') as absent,
        count(*) filter (where status = 'excused') as excused
      from marks group by user_id
    ), requested as materialized (
      select participant.user_id, participant.name,
        coalesce(mark.present, 0) as present, coalesce(mark.absent, 0) as absent,
        coalesce(mark.excused, 0) as excused
      from participants participant left join by_participant mark using (user_id)
    ), page as materialized (
      select * from requested where p_after_user_id is null or user_id > p_after_user_id
      order by user_id limit 51
    ), course_totals as (
      select (select count(*) from elapsed) as elapsed_sessions, count(*) as participants,
        coalesce(sum(present), 0) as present, coalesce(sum(absent), 0) as absent,
        coalesce(sum(excused), 0) as excused
      from requested
    )
    select jsonb_build_object(
      'totals', to_jsonb(course_totals), 'premium', premium, 'completed', completed,
      'lecturers', ratings,
      'participants', coalesce((select jsonb_agg(to_jsonb(participant) order by participant.user_id)
        from (select * from page order by user_id limit 50) participant), '[]'::jsonb),
      'next_after', case when (select count(*) from page) > 50
        then (select user_id from page order by user_id offset 49 limit 1) end
    ) from course_totals
  );
end;
$$;

create function public.course_statistics(p_run_id uuid, p_after_user_id uuid default null)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_statistics(p_run_id, p_after_user_id);
$$;
revoke all on function private.course_statistics(uuid,uuid),
  public.course_statistics(uuid,uuid) from public, anon, authenticated, service_role;
grant execute on function private.course_statistics(uuid,uuid),
  public.course_statistics(uuid,uuid) to authenticated;

notify pgrst, 'reload schema';
commit;
