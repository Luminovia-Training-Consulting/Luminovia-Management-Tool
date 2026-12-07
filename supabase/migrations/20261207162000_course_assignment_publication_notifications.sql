begin;

-- A first publication opens one inbox entry for each current learner.
-- Saving drafts and publishing revisions do not disturb prior read state.
create function private.notify_course_assignment_publication()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  if auth.uid() is null or not private.course_submission_write_enabled() then
    return new;
  end if;

  insert into public.notifications(user_id, kind, resource_id)
  select enrolment.user_id, 'course_assignment_published', new.id
  from public.course_enrolments enrolment
  join public.course_runs run on run.id = enrolment.course_run_id
  join auth.users account on account.id = enrolment.user_id
  join private.notification_preferences preferences on preferences.user_id = enrolment.user_id
  where enrolment.course_run_id = new.run_id
    and enrolment.status = 'enrolled'
    and enrolment.user_id <> auth.uid()
    and run.archived_at is null
    and account.email_confirmed_at is not null
    and preferences.job_updates
    and private.active_company_participant(enrolment.user_id, run.organisation_id)
  on conflict (user_id, kind, resource_id) do nothing;
  return new;
end;
$$;

create trigger notify_course_assignment_publication
  after update of published_version on private.course_assignments
  for each row when (old.published_version is null and new.published_version is not null)
  execute function private.notify_course_assignment_publication();

-- Resolve only the current published title and the authenticated learner's
-- course destination. The inbox carries no instructions, submissions or marks.
create function private.course_assignment_publication_target(p_assignment_id uuid)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
declare
  run_id uuid;
  heading text;
  context jsonb;
begin
  select assignment.run_id, definition.title into run_id, heading
  from private.course_assignments assignment
  join private.course_assignment_definitions definition
    on definition.assignment_id = assignment.id and definition.version = assignment.published_version
  join public.course_enrolments enrolment
    on enrolment.course_run_id = assignment.run_id and enrolment.user_id = auth.uid()
  where assignment.id = p_assignment_id and enrolment.status = 'enrolled';
  if not found then return null; end if;

  context := private.course_workspace_context(run_id);
  if (context->>'lms_enabled')::boolean is not true
    or (context->>'learner')::boolean is not true then return null; end if;

  return jsonb_build_object('title', heading,
    'href', '/courses/' || run_id || '/workspace#course-submissions');
exception when insufficient_privilege then
  return null;
end;
$$;

revoke all on function private.notify_course_assignment_publication(),
  private.course_assignment_publication_target(uuid) from public, anon, authenticated, service_role;

do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.course_notification_target(text,uuid)'::regprocedure,
      $old$if p_kind in ('course_weighted_grade_released','course_text_exam_graded') then$old$,
      $new$if p_kind = 'course_assignment_published' then
    return coalesce(private.course_assignment_publication_target(p_resource),jsonb_build_object('href',null,'title',''));
  elsif p_kind in ('course_weighted_grade_released','course_text_exam_graded') then$new$),
    ('private.academy_notification_target(text,uuid)'::regprocedure,
      $old$when 'course_weighted_grade_released', 'course_text_exam_graded' then$old$,
      $new$when 'course_assignment_published' then
        return private.course_assignment_publication_target(p_resource);
      when 'course_weighted_grade_released', 'course_text_exam_graded' then$new$),
    ('private.notification_delivery_allowed(uuid,text,uuid)'::regprocedure,
      $old$if (select edition from private.installation_identity) <> 'internal' then return false; end if;$old$,
      $new$if p_kind = 'course_assignment_published' then return false; end if;
  if (select edition from private.installation_identity) <> 'internal' then return false; end if;$new$)
  ) changes(signature, anchor, replacement) loop
    definition := pg_catalog.pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition, patch.anchor)) <> 2 then
      raise exception 'Expected one assignment publication notification boundary in %', patch.signature;
    end if;
    execute replace(definition, patch.anchor, patch.replacement);
  end loop;
end;
$migration$;

commit;
