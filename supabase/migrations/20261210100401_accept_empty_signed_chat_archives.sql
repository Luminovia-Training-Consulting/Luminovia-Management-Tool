begin;

-- Empty portal exports still have a proof bound to the current account and
-- room. Unsigned history pages require at least one source row to verify.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.import_chat_archive(uuid,jsonb,uuid,boolean)'::regprocedure);
  anchor constant text := 'if message_count = 0 or not isfinite(captured_at)';
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Expected the chat archive import count validation';
  end if;
  execute replace(definition, anchor, $replacement$if (message_count = 0
    and (p_archive->>'format') is distinct from 'luminovia.chat.archive')
    or not isfinite(captured_at)$replacement$);
end;
$migration$;

commit;
