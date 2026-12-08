-- Realtime cannot apply RLS to physical deletes and their primary keys contain
-- private room membership and reaction information. App listeners consume
-- authorized inserts and updates, including membership tombstones.
begin;

do $$
begin
  if exists (select 1 from pg_catalog.pg_publication where pubname = 'supabase_realtime') then
    alter publication supabase_realtime set (publish = 'insert, update');
  end if;
end;
$$;

commit;
