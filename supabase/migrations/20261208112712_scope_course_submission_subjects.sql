begin;

-- A reviewer's course access and the file owner's eligibility are independent.
-- A completed learner remains current when their company association is active.
create function private.course_has_current_learner(p_run_id uuid, p_user_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select private.current_course_company_participant(p_run_id, p_user_id)
    and exists (
      select 1 from public.course_enrolments enrolment
      where enrolment.course_run_id = p_run_id and enrolment.user_id = p_user_id
        and enrolment.status in ('enrolled', 'completed')
    );
$$;
revoke all on function private.course_has_current_learner(uuid, uuid)
  from public, anon, authenticated, service_role;

do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.course_submissions(uuid,uuid)'::regprocedure,
      'and (reviewer or version.uploaded_by = auth.uid());',
      $new$and (version.uploaded_by = auth.uid() or (reviewer and (
        (context->>'manager')::boolean or private.course_has_current_learner(p_run_id, version.uploaded_by)
      )));$new$),
    ('private.course_submissions(uuid,uuid)'::regprocedure,
      'and (reviewer or document.owner_id = auth.uid())',
      $new$and (document.owner_id = auth.uid() or (reviewer and (
        (context->>'manager')::boolean or private.course_has_current_learner(p_run_id, document.owner_id)
      )))$new$),
    ('private.course_submission_access(uuid,uuid,boolean)'::regprocedure,
      '    and (submission.assignment_id is null or (',
      $new$    and (submission.is_exam or submission.assignment_id is not null
      or document.owner_id = auth.uid() or (context->>'manager')::boolean
      or private.course_has_current_learner(p_run_id, document.owner_id))
    and (submission.assignment_id is null or ($new$),
    ('private.withdraw_course_submission(uuid,uuid)'::regprocedure,
      '  context jsonb;',
      $new$  context jsonb;
  subject_id uuid;
  company_id uuid;$new$),
    ('private.withdraw_course_submission(uuid,uuid)'::regprocedure,
      $old$    perform private.lock_course_submission_upload(p_run_id, auth.uid());
  end if;$old$,
      $new$    perform private.lock_course_submission_upload(p_run_id, auth.uid());
  elsif (context->>'manager')::boolean is not true then
    select version.uploaded_by, run.organisation_id into subject_id, company_id
    from private.course_submissions submission
    join public.document_versions version on version.id = submission.version_id
    join public.course_runs run on run.id = submission.run_id
    where submission.run_id = p_run_id and submission.version_id = p_version_id
      and submission.withdrawn_at is null and not submission.is_exam and submission.assignment_id is null;
    if not found then raise insufficient_privilege; end if;
    if subject_id <> auth.uid() then
      -- Use the same membership-before-enrolment order as company removal.
      if not private.lock_active_course_participant(subject_id, company_id) then
        raise insufficient_privilege;
      end if;
      perform 1 from public.course_enrolments enrolment
      where enrolment.course_run_id = p_run_id and enrolment.user_id = subject_id
        and enrolment.status in ('enrolled', 'completed') for share;
      if not found then raise insufficient_privilege; end if;
    end if;
  end if;$new$),
    ('private.withdraw_course_submission(uuid,uuid)'::regprocedure,
      $old$and ((context->>'manager')::boolean or (context->>'client')::boolean or document.owner_id = auth.uid())$old$,
      $new$and ((context->>'manager')::boolean or document.owner_id = auth.uid()
      or ((context->>'client')::boolean and private.course_has_current_learner(p_run_id, document.owner_id)))$new$)
  ) as patches(signature, previous, replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition, patch.previous)) <> 2 then
      raise exception 'Expected one ordinary file subject boundary in %', patch.signature;
    end if;
    execute replace(definition, patch.previous, patch.replacement);
  end loop;
end;
$migration$;

commit;
