begin;

-- Export through the same bounded, current-role reader under one statement snapshot.
create function public.export_admin_audit_events(
  p_from timestamptz, p_to timestamptz, p_action text, p_search text
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
declare
  page jsonb;
  items jsonb := '[]'::jsonb;
  before_at timestamptz;
  before_id uuid;
begin
  if p_from is null or p_to is null then raise invalid_parameter_value; end if;

  for page_number in 1..10 loop
    page := private.admin_audit_events(p_from,p_to,p_action,p_search,before_at,before_id,100);
    items := items || (page -> 'items');
    if not (page ->> 'has_more')::boolean then
      return jsonb_build_object('format','luminovia.audit.export','version',1,
        'items',items,'from',page -> 'from','to',page -> 'to');
    end if;
    before_at := (page #>> '{next_cursor,at}')::timestamptz;
    before_id := (page #>> '{next_cursor,id}')::uuid;
  end loop;

  raise exception 'Audit export exceeds 1000 matching records' using errcode = '54000';
end;
$$;

revoke all on function public.export_admin_audit_events(timestamptz,timestamptz,text,text)
  from public, anon, authenticated, service_role;
grant execute on function public.export_admin_audit_events(timestamptz,timestamptz,text,text)
  to authenticated;

-- Dedicated editions admit the export through their existing administrator read gate.
do $gate$
declare
  definition text := pg_get_functiondef('private.require_academy_course_access()'::regprocedure);
  anchor constant text := '''/rpc/admin_audit_events'',';
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected dedicated administration read gate';
  end if;
  execute replace(definition,anchor,anchor || ' ''/rpc/export_admin_audit_events'',');
end;
$gate$;

notify pgrst, 'reload schema';
commit;
