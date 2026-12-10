begin;

-- Import review only needs the intersection of destination rosters. Keep the
-- general roster and the marketplace candidate operation available to callers.
create function private.course_json_lecturer_candidates(
  p_roster_organisation_ids uuid[], p_marketplace_organisation_ids uuid[],
  p_search text, p_limit integer
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.require_course_json_management();
  if not private.actor_active() or not private.has_permission('jobs.manage') then
    raise insufficient_privilege;
  end if;
  if p_roster_organisation_ids is null or p_marketplace_organisation_ids is null
    or cardinality(p_roster_organisation_ids) > 120
    or cardinality(p_marketplace_organisation_ids) > 120
    or cardinality(p_roster_organisation_ids) + cardinality(p_marketplace_organisation_ids) = 0
    or coalesce(array_ndims(p_roster_organisation_ids),1) <> 1
    or coalesce(array_ndims(p_marketplace_organisation_ids),1) <> 1
    or p_search is null or length(p_search) > 120
    or p_limit is null or p_limit not between 1 and 50 then
    raise invalid_parameter_value;
  end if;
  if (select count(distinct destination.id)
      from unnest(p_roster_organisation_ids || p_marketplace_organisation_ids) destination(id)) > 120
    or exists (
      select from unnest(p_roster_organisation_ids || p_marketplace_organisation_ids) destination(id)
      where not exists (select from public.organisations organisation
        where organisation.id = destination.id and organisation.archived_at is null)
    ) then
    raise invalid_parameter_value using message = 'Company destination unavailable';
  end if;

  return coalesce((
    with candidates as (
      select member.id, member.display_name
      from private.active_company_lecturers(
        p_roster_organisation_ids[array_lower(p_roster_organisation_ids,1)]
      ) member
      where cardinality(p_marketplace_organisation_ids) = 0
        and strpos(lower(member.display_name), lower(btrim(p_search))) > 0
      union all
      -- Preserve the marketplace shortlist and its ordering before applying
      -- roster criteria, as in the existing review picker.
      select member.id, member.display_name
      from jsonb_to_recordset(case when cardinality(p_marketplace_organisation_ids) > 0 then
        private.course_json_marketplace_lecturer_candidates(
          p_marketplace_organisation_ids,p_search,p_limit
        ) else '[]'::jsonb end) member(id uuid, display_name text)
    )
    select jsonb_agg(to_jsonb(reviewed) order by reviewed.display_name, reviewed.id)
    from (
      select candidate.id, candidate.display_name
      from candidates candidate
      where not exists (
        select from unnest(p_roster_organisation_ids) destination(id)
        where not exists (select from private.company_lecturers membership
          where membership.organisation_id = destination.id
            and membership.lecturer_id = candidate.id)
      )
      order by candidate.display_name, candidate.id limit p_limit
    ) reviewed
  ), '[]'::jsonb);
end;
$$;

create function public.course_json_lecturer_candidates(
  p_roster_organisation_ids uuid[], p_marketplace_organisation_ids uuid[],
  p_search text default '', p_limit integer default 30
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method',true),'') not in ('','POST') then
    raise sqlstate 'PT405' using message = 'Lecturer account selection requires a JSON request body';
  end if;
  return private.course_json_lecturer_candidates(
    p_roster_organisation_ids,p_marketplace_organisation_ids,p_search,p_limit
  );
end;
$$;

revoke all on function private.course_json_lecturer_candidates(uuid[],uuid[],text,integer),
  public.course_json_lecturer_candidates(uuid[],uuid[],text,integer)
from public, anon, authenticated, service_role;
grant execute on function private.course_json_lecturer_candidates(uuid[],uuid[],text,integer),
  public.course_json_lecturer_candidates(uuid[],uuid[],text,integer) to authenticated;

notify pgrst, 'reload schema';
commit;
