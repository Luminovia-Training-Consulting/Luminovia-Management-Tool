begin;

-- Company removal locks membership before it withdraws open enrolments. Pin
-- learner identity and membership in that order before locking the enrolment.
create function private.lock_course_assessment_subject(
  p_run_id uuid, p_company_id uuid, p_user_id uuid, p_statuses text[]
)
returns boolean language plpgsql set search_path = '' as $$
begin
  perform 1 from public.profiles where id = p_user_id and active for share;
  if not found then return false; end if;
  perform 1 from public.user_roles where user_id = p_user_id and role = 'participant' for share;
  if not found then return false; end if;
  perform 1 from private.company_participant_memberships
    where organisation_id = p_company_id and user_id = p_user_id and status = 'active' for share;
  if not found then return false; end if;
  perform 1 from public.course_enrolments
    where course_run_id = p_run_id and user_id = p_user_id and status = any(p_statuses) for share;
  return found;
end;
$$;

revoke all on function private.lock_course_assessment_subject(uuid,uuid,uuid,text[])
  from public, anon, authenticated, service_role;

create function pg_temp.replace_assessment_function(
  p_target regprocedure, p_anchors text[], p_replacements text[]
)
returns void language plpgsql set search_path = '' as $$
declare
  definition text := pg_catalog.pg_get_functiondef(p_target);
  index_value integer;
begin
  for index_value in 1..cardinality(p_anchors) loop
    if cardinality(string_to_array(definition, p_anchors[index_value])) <> 2 then
      raise exception 'Unexpected assessment lock statement % in %', index_value, p_target;
    end if;
    definition := replace(definition, p_anchors[index_value], p_replacements[index_value]);
  end loop;
  execute definition;
end;
$$;

select pg_temp.replace_assessment_function('private.import_course_exam_grades(uuid,integer,jsonb)', array[$old$
    perform 1 from public.course_enrolments enrolment
      join public.profiles profile on profile.id = enrolment.user_id and profile.active
      join public.user_roles participant on participant.user_id = profile.id and participant.role = 'participant'
      join private.company_participant_memberships membership
        on membership.user_id = profile.id and membership.organisation_id = company and membership.status = 'active'
      where enrolment.course_run_id = p_run_id and enrolment.user_id = candidate
        and enrolment.status in ('enrolled','completed')
      for share of enrolment, profile, participant, membership;
    if not found then raise exception 'Reviewed exam enrolment changed' using errcode = 'PT409'; end if;
$old$], array[$new$
    if not private.lock_course_assessment_subject(p_run_id, company, candidate, array['enrolled','completed']) then
      raise exception 'Reviewed exam enrolment changed' using errcode = 'PT409';
    end if;
$new$]);

select pg_temp.replace_assessment_function(
  'private.import_course_text_exam_reviews(private.course_text_exam_versions,jsonb)', array[$old$
    perform 1 from private.course_text_exam_attempts attempt
      join public.course_enrolments enrolment on enrolment.course_run_id = attempt.run_id
        and enrolment.user_id = attempt.learner_id
      join public.profiles profile on profile.id = attempt.learner_id and profile.active
      join public.user_roles participant on participant.user_id = profile.id and participant.role = 'participant'
      join private.company_participant_memberships membership
        on membership.user_id = profile.id and membership.organisation_id = course_org and membership.status = 'active'
      where attempt.run_id = p_exam.run_id and attempt.exam_revision = p_exam.revision
        and attempt.learner_id = target and target <> auth.uid() and attempt.submitted_at is not null
        and enrolment.status in ('enrolled','completed')
      for share of attempt, enrolment, profile, participant, membership;
$old$], array[$new$
    if target = auth.uid() or not private.lock_course_assessment_subject(
      p_exam.run_id, course_org, target, array['enrolled','completed']
    ) then raise exception 'Reviewed exam enrolment changed' using errcode = 'PT409'; end if;
    perform 1 from private.course_text_exam_attempts attempt
      where attempt.run_id = p_exam.run_id and attempt.exam_revision = p_exam.revision
        and attempt.learner_id = target and attempt.submitted_at is not null
      for share of attempt;
$new$]);

select pg_temp.replace_assessment_function('private.import_course_assignment_reviews(uuid,uuid,jsonb)', array[
  '  target uuid;', $old$
    perform 1 from public.course_enrolments enrolment
      join public.profiles profile on profile.id = enrolment.user_id and profile.active
      join public.user_roles participant on participant.user_id = profile.id and participant.role = 'participant'
      join private.company_participant_memberships membership
        on membership.user_id = profile.id and membership.organisation_id = course_org and membership.status = 'active'
      where enrolment.course_run_id = p_run and enrolment.status in ('enrolled','completed')
        and ((attempt.team_id is null and profile.id = attempt.user_id) or exists (
          select 1 from private.course_assignment_team_members member
          where member.team_id = attempt.team_id and member.user_id = profile.id
        ))
      order by profile.id limit 1 for share of enrolment, profile, participant, membership;
    if not found then raise exception 'Reviewed assignment enrolment changed' using errcode = 'PT409'; end if;
$old$], array[$new$  target uuid;
  learner_id uuid;
  subject_locked boolean;$new$, $new$
    subject_locked := false;
    for learner_id in
      select enrolment.user_id from public.course_enrolments enrolment
      where enrolment.course_run_id = p_run and enrolment.status in ('enrolled','completed')
        and ((attempt.team_id is null and enrolment.user_id = attempt.user_id) or exists (
          select 1 from private.course_assignment_team_members member
          where member.team_id = attempt.team_id and member.user_id = enrolment.user_id
        ))
      order by enrolment.user_id
    loop
      subject_locked := private.lock_course_assessment_subject(
        p_run, course_org, learner_id, array['enrolled','completed']);
      if subject_locked then exit; end if;
    end loop;
    if not subject_locked then raise exception 'Reviewed assignment enrolment changed' using errcode = 'PT409'; end if;
$new$]);

select pg_temp.replace_assessment_function('private.lti_ags_service(uuid,text,text,uuid,jsonb)', array[
  '  member uuid;', $old$
  perform 1 from private.lti_subjects subject
  join public.course_enrolments enrolment on enrolment.user_id = subject.user_id and enrolment.course_run_id = tool.run_id
  join private.company_participant_memberships membership on membership.user_id = subject.user_id and membership.organisation_id = run_org
  join public.profiles profile on profile.id = subject.user_id
  where subject.registration_id = tool.id and subject.subject_id = member
    and enrolment.status in ('enrolled','completed') and membership.status = 'active' and profile.active
    and private.active_company_participant(subject.user_id,run_org)
  for share of subject,enrolment,membership,profile;
  if not found then raise exception 'LTI learner unavailable' using errcode = 'PT404'; end if;
$old$], array[$new$  member uuid;
  learner_id uuid;$new$, $new$
  select subject.user_id into learner_id from private.lti_subjects subject
    where subject.registration_id = tool.id and subject.subject_id = member for share;
  if not found or not private.lock_course_assessment_subject(
    tool.run_id, run_org, learner_id, array['enrolled','completed']
  ) then raise exception 'LTI learner unavailable' using errcode = 'PT404'; end if;
$new$]);

select pg_temp.replace_assessment_function(
  'private.set_course_text_exam_time(private.course_text_exam_versions,integer,jsonb)', array[$old$
  perform 1 from public.course_enrolments enrolment
    join public.course_runs run on run.id = enrolment.course_run_id
    join public.profiles profile on profile.id = enrolment.user_id and profile.active
    join public.user_roles learner_role on learner_role.user_id = enrolment.user_id and learner_role.role = 'participant'
    join private.company_participant_memberships member
      on member.user_id = enrolment.user_id and member.organisation_id = run.organisation_id and member.status = 'active'
    where enrolment.course_run_id = p_exam.run_id and enrolment.user_id = target and enrolment.status = 'enrolled'
    for share of enrolment, profile, learner_role, member;
  if not found then raise insufficient_privilege; end if;
$old$], array[$new$
  if not private.lock_course_assessment_subject(p_exam.run_id,
    (select organisation_id from public.course_runs where id = p_exam.run_id), target, array['enrolled']
  ) then raise insufficient_privilege; end if;
$new$]);

-- Both editions share the same target lock. Management may still correct a
-- retained completed enrolment after the company relationship ends.
select pg_temp.replace_assessment_function(
  'private.save_course_session_attendance_before_premium_lock(uuid,uuid,uuid,text,timestamptz,timestamptz,text,text,integer)',
  array['  state_value text; calculated_minutes integer; new_version integer;', $old$
  if not found or session_row.starts_at>now()
     or (not (context->>'manager')::boolean and not private.current_course_company_participant(p_run_id, p_user_id)) or
     not exists(select 1 from public.course_enrolments enrolment
       where enrolment.course_run_id=p_run_id and enrolment.user_id=p_user_id
         and enrolment.status in ('enrolled','completed')) then
    raise exception 'Current course session and enrolment required' using errcode='42501';
  end if;
$old$], array[$new$  state_value text; calculated_minutes integer; new_version integer;
  subject_locked boolean;$new$, $new$
  if not found or session_row.starts_at > now() then
    raise exception 'Current course session and enrolment required' using errcode = '42501';
  end if;
  if (context->>'manager')::boolean then
    perform 1 from public.course_enrolments
      where course_run_id = p_run_id and user_id = p_user_id and status in ('enrolled','completed') for share;
    subject_locked := found;
  else
    subject_locked := private.lock_course_assessment_subject(p_run_id,
      (select organisation_id from public.course_runs where id = p_run_id),
      p_user_id, array['enrolled','completed']);
  end if;
  if not subject_locked then
    raise exception 'Current course session and enrolment required' using errcode = '42501';
  end if;
$new$]);

select pg_temp.replace_assessment_function(
  'private.save_course_session_attendance(uuid,uuid,uuid,text,timestamptz,timestamptz,text,text,integer)',
  array[$old$
    perform 1 from public.course_enrolments enrolment
    where enrolment.course_run_id = p_run_id and enrolment.user_id = p_user_id
      and enrolment.status in ('enrolled', 'completed') for share;
    if not found then raise insufficient_privilege; end if;
$old$], array[E'\n']);

commit;
