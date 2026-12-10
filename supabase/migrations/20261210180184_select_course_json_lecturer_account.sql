begin;

-- Resolve the reviewed account within this installation. Portable packages
-- without an account ID retain their exact, unique display-name matching.
create function private.course_json_assignee_id(p_assignee jsonb, p_allow_account_id boolean)
returns uuid language plpgsql volatile security invoker set search_path = '' as $$
declare
  chosen_account uuid;
  matches uuid[];
begin
  if jsonb_typeof(p_assignee) is distinct from 'object'
    or p_assignee - array['display_name','account_id'] <> '{}'::jsonb
    or jsonb_typeof(p_assignee->'display_name') is distinct from 'string'
    or length(btrim(p_assignee->>'display_name')) not between 1 and 200 then
    raise invalid_parameter_value;
  end if;

  if p_assignee ? 'account_id' then
    if p_allow_account_id is distinct from true
      or jsonb_typeof(p_assignee->'account_id') is distinct from 'string'
      or not pg_catalog.pg_input_is_valid(p_assignee->>'account_id','uuid') then
      raise invalid_parameter_value;
    end if;
    chosen_account := (p_assignee->>'account_id')::uuid;
  end if;

  -- Keep the same profile share lock until the existing staffing checks and
  -- the confirmed import receipt commit. A renamed account requires review.
  select array_agg(candidate.id) into matches from (
    select profile.id from public.profiles profile
    where profile.active and private.lecturer_user(profile.id)
      and (chosen_account is null or profile.id = chosen_account)
      and btrim(profile.display_name) = btrim(p_assignee->>'display_name')
    order by profile.id limit 2 for share
  ) candidate;
  if coalesce(cardinality(matches),0) <> 1 then
    raise exception 'course_json_assignee_unresolved' using errcode = '22023';
  end if;
  return matches[1];
end;
$$;

revoke all on function private.course_json_assignee_id(jsonb,boolean)
from public, anon, authenticated, service_role;

-- Extend only the account lookup. The two import paths still own their
-- original eligibility checks, schedule locks, publication and receipts.
do $migration$
declare
  offer_definition text := pg_get_functiondef('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure);
  history_definition text := pg_get_functiondef('private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)'::regprocedure);
  offer_matches constant text := $anchor$
    if (p_offer->'assignee') - 'display_name' <> '{}'::jsonb
      or jsonb_typeof(p_offer->'assignee'->'display_name') is distinct from 'string'
      or length(btrim(p_offer->'assignee'->>'display_name')) not between 1 and 200 then
      raise invalid_parameter_value;
    end if;
    select array_agg(candidate.id) into selected_lecturers
    from (
      select profile.id from public.profiles profile
      where profile.active and private.lecturer_user(profile.id)
        and btrim(profile.display_name) = btrim(p_offer->'assignee'->>'display_name')
      order by profile.id
      limit 2 for share
    ) candidate;
    if coalesce(cardinality(selected_lecturers),0) <> 1 then
      raise exception 'course_json_assignee_unresolved' using errcode = '22023';
    end if;
    lecturer_id := selected_lecturers[1];$anchor$;
  history_matches constant text := $anchor$
  select array_agg(candidate.id) into selected from (
    select profile.id from public.profiles profile
    where profile.active and private.lecturer_user(profile.id)
      and btrim(profile.display_name) = btrim(p_offer->'assignee'->>'display_name')
    order by profile.id limit 2 for share
  ) candidate;
  if coalesce(cardinality(selected),0) <> 1 then
    raise exception 'course_json_assignee_unresolved' using errcode = '22023';
  end if;
  lecturer := selected[1];$anchor$;
  history_fields constant text := $anchor$((p_offer->'assignee') - 'display_name')$anchor$;
  offer_variable constant text := E'  selected_lecturers uuid[];\n';
  history_variable constant text := E'  selected uuid[];\n';
begin
  if cardinality(string_to_array(offer_definition, offer_matches)) <> 2
    or cardinality(string_to_array(offer_definition, offer_variable)) <> 2
    or cardinality(string_to_array(history_definition, history_matches)) <> 2
    or cardinality(string_to_array(history_definition, history_fields)) <> 2
    or cardinality(string_to_array(history_definition, history_variable)) <> 2 then
    raise exception 'Unexpected course JSON assignee lookup';
  end if;
  execute replace(replace(offer_definition, offer_variable, ''), offer_matches,
    $replace$
    lecturer_id := private.course_json_assignee_id(p_offer->'assignee',company_only);$replace$);
  execute replace(replace(replace(history_definition, history_variable, ''), history_fields,
    $replace$((p_offer->'assignee') - array['display_name','account_id'])$replace$), history_matches,
    $replace$
  lecturer := private.course_json_assignee_id(p_offer->'assignee',true);$replace$);
end;
$migration$;

-- Let staff who can import course offers also read the current members of
-- the destination roster. Candidate discovery and roster edits still require
-- the original organisation-management scope.
do $migration$
declare
  definition text := pg_get_functiondef('private.company_lecturer_roster(uuid)'::regprocedure);
  read_guard constant text := $anchor$not (staff or private.client_has_organisation(p_organisation_id))$anchor$;
begin
  if cardinality(string_to_array(definition, read_guard)) <> 2 then
    raise exception 'Unexpected company lecturer roster read guard';
  end if;
  execute replace(definition, read_guard, $replace$not (
       staff or private.client_has_organisation(p_organisation_id)
       or (private.has_role(array['admin','management'])
         and private.has_permission('courses.manage') and private.has_permission('jobs.manage'))
     )$replace$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
