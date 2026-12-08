begin;

-- Keep the stored instant from an older request when its original local wall
-- time is retried. A new request must specify an unambiguous offset.
create function private.client_request_session_instant(p_input text, p_previous text)
returns timestamptz language plpgsql stable set search_path = '' as $$
begin
  if p_input ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt ][0-9]{2}:[0-9]{2}(:[0-9]{2}(\.[0-9]+)?)?([Zz]|[+-][0-9]{2}(:?[0-9]{2})?)$' then
    return p_input::timestamptz;
  end if;
  if p_previous is not null
    and p_input ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt ][0-9]{2}:[0-9]{2}(:[0-9]{2}(\.[0-9]+)?)?$'
    and p_input::timestamp is not distinct from p_previous::timestamp then
    return p_previous::timestamptz;
  end if;
  raise exception 'An explicit session time offset is required' using errcode = '22023';
exception when invalid_datetime_format or datetime_field_overflow then
  raise exception 'Invalid session time' using errcode = '22023';
end;
$$;
revoke all on function private.client_request_session_instant(text,text)
  from public, anon, authenticated, service_role;

do $migration$
declare
  definition text := pg_get_functiondef('private.create_client_request_record(uuid,jsonb,uuid)'::regprocedure);
  anchor text;
  lookup constant text := $fragment$      perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('client-request:'||auth.uid()::text,0));
 select * into r from private.client_course_requests where requested_by=auth.uid() and client_id=p_client_id;$fragment$;
begin
  if cardinality(string_to_array(definition, lookup)) <> 2 then
    raise exception 'Unexpected customer request receipt lookup';
  end if;
  definition := replace(definition, lookup, '');

  anchor := $old$for k in select jsonb_object_keys(p_payload) loop$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer request input check';
  end if;
  definition := replace(definition, anchor, lookup || E'\n ' || anchor);

  anchor := $old$tz text; gross numeric; total numeric;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer request variables';
  end if;
  definition := replace(definition, anchor, anchor || ' session_number integer; previous_session jsonb;');

  anchor := $old$for s in select value from jsonb_array_elements(p_payload->'sessions') loop$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer request session loop';
  end if;
  definition := replace(definition, anchor, $new$for s, session_number in
   select value, (ordinality - 1)::integer from jsonb_array_elements(p_payload->'sessions') with ordinality
 loop$new$);

  anchor := $old$  starts=(s->>'starts_at')::timestamptz;ends=(s->>'ends_at')::timestamptz;
  if starts is null or ends is null or starts<=clock_timestamp() or ends<=starts or not isfinite(starts) or not isfinite(ends) then raise exception 'Future finite sessions required' using errcode='22023';end if;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer request time validation';
  end if;
  definition := replace(definition, anchor, $new$  previous_session := (r.payload->'sessions')->session_number;
  starts := private.client_request_session_instant(s->>'starts_at', previous_session->>'starts_at');
  ends := private.client_request_session_instant(s->>'ends_at', previous_session->>'ends_at');
  if ends<=starts or not isfinite(starts) or not isfinite(ends) then
    raise exception 'Future finite sessions required' using errcode='22023';
  end if;$new$);

  anchor := $old$ if found then if r.organisation_id is distinct from p_organisation_id or r.payload is distinct from normalized then raise exception 'Request idempotency conflict' using errcode='22023';end if;return r.id;end if;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer request receipt comparison';
  end if;
  execute replace(definition, anchor, $new$ if r.id is not null then
  if r.organisation_id is distinct from p_organisation_id
    or r.payload - 'sessions' is distinct from normalized - 'sessions'
    or exists (
      select 1
      from jsonb_array_elements(r.payload->'sessions') with ordinality as previous(data, slot)
      full join jsonb_array_elements(sessions) with ordinality as requested(data, slot) using (slot)
      where row((previous.data->>'starts_at')::timestamptz, (previous.data->>'ends_at')::timestamptz)
        is distinct from row((requested.data->>'starts_at')::timestamptz, (requested.data->>'ends_at')::timestamptz)
    ) then
    raise exception 'Request idempotency conflict' using errcode='22023';
  end if;
  return r.id;
 end if;
 if exists (
   select 1 from jsonb_array_elements(sessions) session
   where (session->>'starts_at')::timestamptz <= clock_timestamp()
 ) then raise exception 'Future finite sessions required' using errcode='22023';end if;$new$);
end;
$migration$;

alter function private.create_client_request_record(uuid,jsonb,uuid) set timezone to 'UTC';

commit;
