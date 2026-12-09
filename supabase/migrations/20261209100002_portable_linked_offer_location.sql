begin;

-- A portable onsite offer can carry its own plain destination label. Links
-- and recognizable access credentials stay in the source installation.
create function private.course_json_offer_location_allowed(p_location text) returns boolean
language sql immutable set search_path = '' as $$
  select p_location is not null and length(p_location) <= 500
    and p_location !~* '([[:alpha:]][[:alnum:]+.-]*://|www[.]|\m(https?|ftp|file|data|mailto|tel):)'
    and p_location !~* '\m(password|passwort|kennwort|passcode|zugangscode|access[[:space:]_-]*code|meeting[[:space:]_-]*id|api[[:space:]_-]*key|token|pin)\M[[:space:]]*[:=]'
    and p_location !~* '\m(passcode|zugangscode|access[[:space:]_-]*code|meeting[[:space:]_-]*id|pin)\M[[:space:]]+[0-9]'
$$;
revoke all on function private.course_json_offer_location_allowed(text)
  from public, anon, authenticated, service_role;

-- Keep the optional field separate from the course venue. The existing
-- versioned draft edit applies it after the linked native creator and before
-- optional publication. A missing field keeps the native inherited venue.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.course_json_export(uuid,uuid,uuid,boolean,boolean,boolean)'::regprocedure,
      $old$        and length(source_job.location) <= 500 and source_job.location !~* '([[:alpha:]][[:alnum:]+.-]*://|www\.)' then$old$,
      $new$        and private.course_json_offer_location_allowed(source_job.location) then$new$),
    ('private.course_json_export(uuid,uuid,uuid,boolean,boolean,boolean)'::regprocedure,
      $old$          and length(source_run.venue) <= 500 and source_run.venue !~* '([[:alpha:]][[:alnum:]+.-]*://|www\.)' then$old$,
      $new$          and private.course_json_offer_location_allowed(source_run.venue) then$new$),
    ('private.import_course_json(uuid,uuid,jsonb,boolean)'::regprocedure,
      $old$          or length(run->>'venue') > 500 or (run->>'venue') ~* '([[:alpha:]][[:alnum:]+.-]*://|www\.)'))$old$,
      $new$          or not private.course_json_offer_location_allowed(run->>'venue')))$new$),
    ('private.course_json_offer_export(uuid)'::regprocedure,
      $old$  ) || case when assignee is null then '{}'::jsonb$old$,
      $new$  ) || case when linked_course and job.delivery_type = 'onsite'
    and private.course_json_offer_location_allowed(job.location)
    then jsonb_build_object('location', job.location) else '{}'::jsonb
  end || case when assignee is null then '{}'::jsonb$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$'pricing','assignee','topics')$old$,
      $new$'pricing','assignee','topics','location')$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$  first_session timestamptz;$old$,
      $new$  first_session timestamptz;
  run_delivery_type text;
  run_venue text;$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$  linked_course := (p_offer->>'linked_course')::boolean;$old$,
      $new$  linked_course := (p_offer->>'linked_course')::boolean;
  if p_offer ? 'location' and (not linked_course or jsonb_typeof(p_offer->'location') is distinct from 'string'
    or not private.course_json_offer_location_allowed(p_offer->>'location')) then
    raise exception 'course_json_offer_location_invalid' using errcode = '22023';
  end if;$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$    perform 1 from public.course_runs
    where id = p_run_id and organisation_id = p_organisation_id and archived_at is null
    for share;
    if not found then raise invalid_parameter_value; end if;$old$,
      $new$    select delivery_type, venue into run_delivery_type, run_venue from public.course_runs
    where id = p_run_id and organisation_id = p_organisation_id and archived_at is null
    for share;
    if not found then raise invalid_parameter_value; end if;
    if p_offer ? 'location' then
      if run_delivery_type <> 'onsite' then
        raise exception 'course_json_offer_location_invalid' using errcode = '22023';
      end if;
      if p_offer->>'location' is distinct from run_venue then
        edit_payload := edit_payload || jsonb_build_object('location', p_offer->'location');
      end if;
    end if;$new$)
  ) as patches(signature, old_source, new_source)
  loop
    definition := pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition, patch.old_source)) <> 2 then
      raise exception 'Unexpected portable offer location anchor in %', patch.signature;
    end if;
    execute replace(definition, patch.old_source, patch.new_source);
  end loop;
end;
$migration$;

commit;
