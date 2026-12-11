begin;

-- Keep the confirmed staffing and billing gates. Expose a safe reason for
-- known import refusals, and allow existing audited fee corrections to change unit.
do $migration$
declare patch record; definition text;
begin
  for patch in select * from (values
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)',
      $old$if assignment->>'status' is distinct from 'confirmed' then
        raise exception 'course_json_assignee_ineligible' using errcode = '22023';$old$,
      $new$if assignment->>'status' is distinct from 'confirmed' then
        raise exception 'course_json_assignee_ineligible' using errcode = '22023',
          detail = coalesce(assignment->>'status','not_eligible');$new$),
    ('private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)',
      $old$  if private.job_lecturer_blocked(recorded_job_id,lecturer)$old$,
      $new$  if remaining_start is not null and not exists (
    select from private.takeover_requirements(recorded_job_id,lecturer,remaining_start,remaining_end) gate
    where gate.status = 'eligible'
  ) then
    raise exception 'course_json_assignee_ineligible' using errcode = '22023', detail = 'prerequisite_missing';
  end if;
  if private.job_lecturer_blocked(recorded_job_id,lecturer)$new$),
    ('private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)',
      $old$      not exists (
        select from private.takeover_requirements(recorded_job_id,lecturer,remaining_start,remaining_end) gate
        where gate.status = 'eligible'
      )
      or exists ($old$,
      $new$      exists ($new$),
    ('private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)',
      $old$exception when exclusion_violation then
  raise exception 'course_json_assignee_ineligible' using errcode = '22023';$old$,
      $new$exception when exclusion_violation then
  raise exception 'course_json_assignee_ineligible' using errcode = '22023', detail = 'conflict';$new$),
    ('private.save_assignment_change(uuid,uuid,jsonb,integer,uuid)',
      $old$array['direct_fee_correction','amount','total_amount']$old$,
      $new$array['direct_fee_correction','amount','total_amount','rate_unit']$new$),
    ('private.can_apply_assignment_direct_correction_before_json(private.assignment_change_requests)',
      $old$private.assignment_change_normalize(p_request.original,'{}'::jsonb)-array['amount','total_amount']
        = p_request.proposed-array['amount','total_amount','direct_fee_correction']$old$,
      $new$private.assignment_change_normalize(p_request.original,'{}'::jsonb)-array['amount','total_amount','rate_unit']
        = p_request.proposed-array['amount','total_amount','rate_unit','direct_fee_correction']$new$),
    ('private.require_fresh_course_json_batch_item(uuid,uuid,jsonb,boolean)',
      $old$if p_create_copy or exists(select from private.course_json_import_receipts
      where actor_id = auth.uid() and request_id = p_request_id) then return; end if;
  matched := private.course_json_batch_existing(items);$old$,
      $new$if exists(select from private.course_json_import_receipts
      where actor_id = auth.uid() and request_id = p_request_id) then return; end if;
  matched := private.course_json_batch_existing(items);
  -- An intentional parallel group can use another lecturer. The same lecturer
  -- on the existing course or assignment is still an exact duplicate.
  if p_create_copy and not exists (
    select from jsonb_each(matched) entry
    cross join lateral jsonb_array_elements(entry.value) match
    join public.jobs job on (match->>'kind' = 'job' and job.id = (match->>'id')::uuid)
      or (match->>'kind' = 'course_run' and job.course_run_id = (match->>'id')::uuid)
    join public.job_claims claim on claim.job_id = job.id and claim.status = 'confirmed'
    join public.profiles lecturer on lecturer.id = claim.lecturer_id
    where case when offer->'assignee' ? 'account_id'
      then claim.lecturer_id::text = lower(offer->'assignee'->>'account_id')
      else btrim(lecturer.display_name) = btrim(offer->'assignee'->>'display_name') end
  ) then return; end if;$new$),
    ('private.set_job_commission_priced(uuid,numeric,numeric,numeric,numeric)',
      $old$    gross_total_amount = excluded.gross_total_amount,
    currency = excluded.currency,$old$,
      $new$    gross_total_amount = excluded.gross_total_amount,
    platform_percent = excluded.platform_percent,
    platform_total_amount = excluded.platform_total_amount,
    lecturer_net_amount = excluded.lecturer_net_amount,
    lecturer_net_total_amount = excluded.lecturer_net_total_amount,
    currency = excluded.currency,$new$)
  ) as patches(signature,before,after)
  loop
    definition := pg_get_functiondef(patch.signature::regprocedure);
    if cardinality(string_to_array(definition,patch.before)) <> 2 then
      raise exception 'Unexpected course import or fee update boundary: %',patch.signature;
    end if;
    execute replace(definition,patch.before,patch.after);
  end loop;
end;
$migration$;

-- A current personal agreement and a cleared CV authorize ordinary takeover.
-- An uploaded company agreement is a separate company record. Existing
-- explicitly granted staff overrides remain available for their own workflows.
create or replace function private.takeover_requirements_with_exception(
  p_job uuid,p_lecturer uuid,p_starts timestamptz,p_ends timestamptz,p_assignment_exception boolean
) returns table(status text,contract_id uuid)
language plpgsql stable set search_path = '' as $$
declare
  personal_contract uuid := private.current_contract_for_interval(p_lecturer,p_starts,p_ends);
  exempt boolean := p_assignment_exception or private.lecturer_takeover_exempt(p_lecturer);
begin
  if not exempt and (personal_contract is null or not exists (
    select 1 from public.documents cv
    join public.document_versions version on version.id = cv.current_version_id
      and version.document_id = cv.id and version.status = 'clean'
    where cv.owner_id = p_lecturer and cv.scope = 'personal' and cv.kind = 'cv'
      and cv.deleted_at is null and cv.status = 'clean'
  )) then
    return query select 'prerequisite_missing'::text,null::uuid;
    return;
  end if;
  return query select 'eligible'::text,personal_contract;
end;
$$;

commit;
