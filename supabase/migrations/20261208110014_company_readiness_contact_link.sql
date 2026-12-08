begin;

-- The company readiness projection already verified the course's exact
-- organisation. Use that identity for its contact handoff.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.readiness_snapshot_for_start(uuid,boolean)'::regprocedure);
  anchor constant text := $old$'responsible','company','href','/client')$old$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Expected one company readiness contact destination';
  end if;
  execute replace(definition, anchor, $new$'responsible','company','href',
         '/client?company='||r.organisation_id||'#company-dispatch')$new$);
end;
$migration$;

commit;
