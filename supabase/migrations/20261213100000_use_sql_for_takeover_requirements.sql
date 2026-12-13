begin;

-- Keep the named job argument for callers that use the existing signature.
create or replace function private.takeover_requirements_with_exception(
  p_job uuid,p_lecturer uuid,p_starts timestamptz,p_ends timestamptz,p_assignment_exception boolean
) returns table(status text,contract_id uuid)
language sql stable set search_path = '' as $$
  with requirements as materialized (
    select private.current_contract_for_interval(p_lecturer,p_starts,p_ends) as personal_contract,
      p_assignment_exception or private.lecturer_takeover_exempt(p_lecturer) as exempt
  ), decision as (
    select personal_contract,
      not exempt and (personal_contract is null or not exists (
        select 1 from public.documents cv
        join public.document_versions version on version.id = cv.current_version_id
          and version.document_id = cv.id and version.status = 'clean'
        where cv.owner_id = p_lecturer and cv.scope = 'personal' and cv.kind = 'cv'
          and cv.deleted_at is null and cv.status = 'clean'
      )) as missing
    from requirements
  )
  select case when missing then 'prerequisite_missing' else 'eligible' end,
    case when missing then null else personal_contract end
  from decision;
$$;

commit;
