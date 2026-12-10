begin;

-- Gross-priced teaching offers also provision a private client billing request.
-- Keep the customer limit while accommodating a single supported staff batch.
-- The existing actor mutex, request receipt and organisation checks still apply.
do $migration$
declare
  definition text := pg_get_functiondef('private.create_client_request_record(uuid,jsonb,uuid)'::regprocedure);
  anchor constant text := $anchor$created_at>clock_timestamp()-interval '1 hour')>=20$anchor$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected client course request rate guard';
  end if;
  execute replace(definition, anchor, $limit$created_at>clock_timestamp()-interval '1 hour')>=
    (case when private.has_role(array['admin','management'])
      and private.has_permission('courses.manage') and private.has_permission('jobs.manage')
    then 120 else 20 end)$limit$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
