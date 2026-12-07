begin;

-- Keep the existing endpoint and support course-manager provisioning in the internal portal.
create or replace function private.academy_ensure_course_chat(p_run_id uuid)
returns uuid language plpgsql security definer set search_path = '' as $$
declare
  channel_id uuid;
  channel_title text;
  company_id uuid;
  member_id uuid;
  is_internal boolean := (select edition = 'internal' from private.installation_identity);
begin
  if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
  if is_internal then
    perform private.lock_course_premium(p_run_id);
  else
    perform private.lock_academy_course_access();
  end if;
  perform 1 from public.profiles where id = auth.uid() and active for share;
  if not found then raise insufficient_privilege; end if;
  select template.title, org.id into channel_title, company_id
  from public.course_runs run
  join public.course_templates template on template.id = run.template_id
  join public.organisations org on org.id = run.organisation_id
  where run.id = p_run_id and run.archived_at is null and org.archived_at is null
  for no key update of run for share of org;
  if not found or not private.has_permission('courses.manage') then raise insufficient_privilege; end if;

  -- The existing job-based room creator uses the same lock and unique index.
  perform pg_catalog.pg_advisory_xact_lock(
    pg_catalog.hashtextextended('participant-course:' || p_run_id::text, 0)
  );
  select id into channel_id from public.chat_rooms
  where course_run_id = p_run_id and kind = 'participant_course' for update;
  if found then
    if (case when is_internal then private.can_access_chat_room(channel_id)
        else private.academy_course_chat_member(channel_id) end) is not true then
      raise insufficient_privilege;
    end if;
    return channel_id;
  end if;
  insert into public.chat_rooms(kind, title, owner_id, course_run_id)
  values ('participant_course', left(channel_title, 120), auth.uid(), p_run_id)
  returning id into channel_id;
  insert into public.chat_members(room_id, user_id) values (channel_id, auth.uid());
  insert into private.participant_chat_origins(room_id, user_id, manual) values (channel_id, auth.uid(), true);

  for member_id in
    select enrolment.user_id from public.course_enrolments enrolment
    where enrolment.course_run_id = p_run_id and enrolment.status in ('enrolled', 'completed')
      and private.active_company_participant(enrolment.user_id, company_id)
    union
    select claim.lecturer_id
    from public.job_claims claim
    join public.jobs job on job.id = claim.job_id
    where is_internal and job.course_run_id = p_run_id and claim.status = 'confirmed'
      and private.lecturer_user(claim.lecturer_id)
      and not private.course_lecturer_blocked(p_run_id, claim.lecturer_id)
    union
    select assignment.instructor_id from private.academy_course_instructors assignment
    join public.job_claims claim on claim.id = assignment.claim_id and claim.status = 'confirmed'
    where not is_internal and assignment.course_id = p_run_id and assignment.released_at is null
      and private.profile_staff(assignment.instructor_id)
  loop
    perform private.participant_chat_assignment_grant(channel_id, member_id);
    insert into public.chat_members(room_id, user_id) values (channel_id, member_id);
  end loop;
  insert into public.audit_events(actor_id, action, resource_id, details)
  values (auth.uid(), 'course.chat.opened', channel_id, jsonb_build_object('run_id', p_run_id));
  return channel_id;
end;
$$;

commit;
