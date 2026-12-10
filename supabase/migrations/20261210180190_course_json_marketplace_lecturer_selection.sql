begin;

-- The selection precedes offer creation. Return only active lecturer names and
-- IDs for staff who could import the offer, checking every destination in a batch.
create function private.course_json_marketplace_lecturer_candidates(
  p_organisation_ids uuid[],p_search text,p_limit integer
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.require_course_json_management();
  if not private.actor_active() or not private.has_permission('jobs.manage') then
    raise insufficient_privilege;
  end if;
  if p_organisation_ids is null or cardinality(p_organisation_ids) > 120
    or coalesce(array_ndims(p_organisation_ids),1) <> 1
    or p_search is null or length(p_search) > 120
    or p_limit is null or p_limit not between 1 and 50 then
    raise invalid_parameter_value;
  end if;
  if exists (
    select from unnest(p_organisation_ids) target(id)
    where not exists (select from public.organisations organisation
      where organisation.id = target.id and organisation.archived_at is null)
  ) then
    raise invalid_parameter_value using message = 'Company destination unavailable';
  end if;

  return coalesce((
    select jsonb_agg(to_jsonb(candidate) order by candidate.display_name, candidate.id)
    from (
      select profile.id, btrim(profile.display_name) as display_name
      from public.profiles profile
      where profile.active and private.lecturer_user(profile.id)
        and length(btrim(profile.display_name)) between 1 and 200
        and strpos(lower(profile.display_name), lower(btrim(p_search))) > 0
        and not exists (
          select from private.company_lecturer_blocks restriction
          where restriction.lecturer_id = profile.id and restriction.blocked
            and restriction.organisation_id = any(p_organisation_ids)
        )
      order by display_name, profile.id limit p_limit
    ) candidate
  ), '[]'::jsonb);
end;
$$;

create function public.course_json_marketplace_lecturer_candidates(
  p_organisation_ids uuid[] default '{}'::uuid[],p_search text default '',p_limit integer default 30
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  -- Keep account search terms and company selections in the request body.
  if coalesce(current_setting('request.method',true),'') not in ('','POST') then
    raise sqlstate 'PT405' using message = 'Lecturer account selection requires a JSON request body';
  end if;
  return private.course_json_marketplace_lecturer_candidates(p_organisation_ids,p_search,p_limit);
end;
$$;

revoke all on function private.course_json_marketplace_lecturer_candidates(uuid[],text,integer),
  public.course_json_marketplace_lecturer_candidates(uuid[],text,integer)
from public, anon, authenticated, service_role;
grant execute on function private.course_json_marketplace_lecturer_candidates(uuid[],text,integer),
  public.course_json_marketplace_lecturer_candidates(uuid[],text,integer) to authenticated;

-- The reviewed account is resolved by its ID and current label. Recheck the
-- selected company's restrictions under the same lecturer lock as live blocking
-- and staffing, even for standalone net offers without a company ledger.
do $migration$
declare
  definition text := pg_get_functiondef('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure);
  lookup constant text := $anchor$private.course_json_assignee_id(p_offer->'assignee',company_only)$anchor$;
  assignment constant text := $anchor$    if lecturer_id is not null then
      select * into strict job from public.jobs where id = job_id;$anchor$;
begin
  if cardinality(string_to_array(definition,lookup)) <> 2
    or cardinality(string_to_array(definition,assignment)) <> 2 then
    raise exception 'Unexpected course JSON assignee lookup or staffing path';
  end if;
  definition := replace(definition, lookup, $new$private.course_json_assignee_id(p_offer->'assignee',true)$new$);
  execute replace(definition, assignment, $new$    if lecturer_id is not null then
      if not company_only then
        perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(lecturer_id::text,0));
        if private.company_lecturer_blocked(p_organisation_id,lecturer_id) then
          raise exception 'course_json_assignee_ineligible' using errcode = '22023';
        end if;
      end if;
      select * into strict job from public.jobs where id = job_id;$new$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
