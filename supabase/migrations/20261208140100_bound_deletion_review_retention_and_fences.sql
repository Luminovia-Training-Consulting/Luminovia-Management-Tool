begin;

create index deletion_plans_expiry on private.deletion_plans(expires_at, id);
create index deletion_permits_expiry on private.deletion_permits(expires_at, id);

-- Confirmed operations carry their own immutable plan ID, scope and receipt.
-- Expired review payloads and permits need not retain the reviewed identities.
create or replace function private.prune_administration_activity()
returns integer language sql set search_path = '' as $$
  with due as (
    select id from private.administration_activity
    where created_at <= statement_timestamp() - interval '720 hours'
    order by created_at, id limit 10000 for update skip locked
  ), removed as (
    delete from private.administration_activity activity using due
    where activity.id = due.id returning activity.id
  ), expired_plans as (
    select id from private.deletion_plans where expires_at <= statement_timestamp()
    order by expires_at, id limit 10000 for update skip locked
  ), removed_plans as (
    delete from private.deletion_plans plan using expired_plans
    where plan.id = expired_plans.id
  ), expired_permits as (
    select id from private.deletion_permits where expires_at <= statement_timestamp()
    order by expires_at, id limit 10000 for update skip locked
  ), removed_permits as (
    delete from private.deletion_permits permit using expired_permits
    where permit.id = expired_permits.id
  )
  select count(*)::integer from removed;
$$;

-- An in-flight worker continues to use the exact permit's audit actor after
-- the operation lock. Let maintenance skip it until the transaction finishes.
do $$
declare definition text := pg_get_functiondef('private.deletion_require_permit(uuid,uuid)'::regprocedure);
declare locking constant text := 'p.expires_at>clock_timestamp() for update of op;';
begin
  if strpos(definition, locking) = 0 then raise exception 'Unexpected deletion worker permit lock'; end if;
  execute replace(definition, locking, 'p.expires_at>clock_timestamp() for update of op for share of p;');
end;
$$;

create or replace function private.deletion_row_fenced(p_table text, p_row jsonb)
returns boolean language plpgsql stable security definer set search_path = '' as $$
declare
  operation record;
  entry jsonb;
  reference record;
  matched boolean;
  join_sql text;
  row_relation oid;
  related_relations oid[];
  target_kinds text[];
  approved_operation text := current_setting('private.deletion_operation', true);
  worker boolean := current_setting('role', true) = 'service_role';
begin
  if p_row->>'id' is not null then
    select array_agg(key) into target_kinds
    from jsonb_each_text(private.deletion_registry()) kind where kind.value = p_table;
    if target_kinds is not null and exists (
      select 1 from private.deletion_operations op
      where op.status = 'completed' and op.target_id = (p_row->>'id')::uuid
        and op.kind = any(target_kinds)
    ) then return true; end if;
  end if;

  if not exists (select 1 from private.deletion_operations where status <> 'completed') then
    return false;
  end if;

  row_relation := p_table::regclass;
  select array_prepend(row_relation, coalesce(array_agg(distinct c.confrelid), '{}'::oid[]))
    into related_relations from pg_catalog.pg_constraint c
    where c.contype = 'f' and c.conrelid = row_relation;

  for operation in select id, scope from private.deletion_operations where status <> 'completed' loop
    if worker and approved_operation = operation.id::text then continue; end if;
    for entry in select value from jsonb_array_elements(operation.scope)
      where (value->>'table')::regclass = any(related_relations)
    loop
      if entry->>'table' = p_table then
        execute format('select (%s) from jsonb_populate_record(null::%s,$1) x', entry->>'predicate', p_table)
          into matched using p_row;
        if matched then return true; end if;
      end if;
      for reference in select c.conkey, c.confkey, c.confrelid from pg_catalog.pg_constraint c
        where c.contype = 'f' and c.conrelid = row_relation and c.confrelid = (entry->>'table')::regclass
      loop
        select string_agg(format('x.%I=y.%I', a.attname, b.attname), ' and ' order by k.n) into join_sql
        from unnest(reference.conkey, reference.confkey) with ordinality k(a,b,n)
        join pg_catalog.pg_attribute a on a.attrelid = row_relation and a.attnum = k.a
        join pg_catalog.pg_attribute b on b.attrelid = reference.confrelid and b.attnum = k.b;
        execute format('select exists(select 1 from jsonb_populate_record(null::%s,$1) x join %s y on %s where %s)',
          p_table, entry->>'table', join_sql, replace(entry->>'predicate', 'x.', 'y.')) into matched using p_row;
        if matched then return true; end if;
      end loop;
    end loop;
  end loop;
  return false;
end;
$$;

-- Apply the same format to every layer that hashes a reviewed row.
alter function private.deletion_snapshot(text,uuid) set timezone to 'UTC';

commit;
