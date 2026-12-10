begin;

-- Keep the reviewed course graph frozen to exact keys. A native UUID predicate
-- can use its primary index during review, the write fence and worker cleanup.
-- Preserve the existing composite selectors and live outbox safeguards.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.deletion_scope_before_portable_course_json(text,uuid)'::regprocedure);
  patch record;
begin
  for patch in select * from (values
    ($old$  identities text;$old$, $new$  identities text;
  uuid_key text;
  frozen_selector text;$new$),
    ($old$    select string_agg(format('x.%I', attribute.attname), ',' order by key.ordinality) into keys$old$,
     $new$    select string_agg(format('x.%I', attribute.attname), ',' order by key.ordinality),
      case when count(*) = 1 and bool_and(attribute.atttypid = 'pg_catalog.uuid'::regtype)
        then min(format('x.%I', attribute.attname)) end into keys, uuid_key$new$),
    ($old$    execute format('select string_agg(quote_literal(row(%1$s)::text),'','' order by row(%1$s)::text)
      from %2$s x where %3$s', keys, dependency.relation, dependency.predicate) into identities;$old$,
     $new$    if uuid_key is not null then
      execute format('select string_agg(quote_literal(%1$s::text),'','' order by %1$s)
        from %2$s x where %3$s', uuid_key, dependency.relation, dependency.predicate) into identities;
      frozen_selector := format('%s = any(array[%s]::uuid[])', uuid_key, identities);
    else
      execute format('select string_agg(quote_literal(row(%1$s)::text),'','' order by row(%1$s)::text)
        from %2$s x where %3$s', keys, dependency.relation, dependency.predicate) into identities;
      frozen_selector := format('row(%s)::text in (%s)', keys, identities);
    end if;$new$),
    ($old$          format('(%s) or (row(%s)::text in (%s))', dependency.predicate, keys, identities)$old$,
     $new$          format('(%s) or (%s)', dependency.predicate, frozen_selector)$new$),
    ($old$        format('row(%s)::text in (%s)', keys, identities));$old$,
     $new$        frozen_selector);$new$)
  ) as changes(before_code, after_code) loop
    if cardinality(string_to_array(definition,patch.before_code)) <> 2 then
      raise exception 'Expected the reviewed internal course deletion selectors';
    end if;
    definition := replace(definition,patch.before_code,patch.after_code);
  end loop;
  execute definition;
end;
$migration$;

-- A relation with zero rows in this statement snapshot cannot have an inbound
-- reference to its selected rows. Retain its exact zero count and hash.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.deletion_snapshot_before_owned_cascade(text,uuid)'::regprocedure);
  anchor constant text := $old$counts=counts||jsonb_build_object(entry->>'table',n);hashes=hashes||jsonb_build_object(entry->>'table',digest);$old$;
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the reviewed deletion counts and hashes';
  end if;
  execute replace(definition,anchor,anchor || E'\n  if n=0 then continue;end if;');
end;
$migration$;

-- Lock the exact already-reviewed relation graph for courses, then recompute
-- the complete scope under those locks before installing the irreversible fence.
-- A changed relation, row, blocker or hash still rejects the entire operation.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.deletion_confirm(uuid,uuid,text)'::regprocedure);
  anchor constant text := $old$snapshot=private.deletion_snapshot(plan.kind,plan.target_id);$old$;
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 or
    position('if private.deletion_snapshot(plan.kind,plan.target_id) is distinct from snapshot' in definition) = 0 then
    raise exception 'Expected the second deletion scope comparison under relation locks';
  end if;
  execute replace(definition,anchor,
    $new$snapshot=case when plan.kind='course_run' then plan.snapshot else private.deletion_snapshot(plan.kind,plan.target_id) end;$new$);
end;
$migration$;

-- These short-lived queries inspect a bounded reviewed graph. Avoid paying LLVM
-- compilation costs for the generated selectors, counts and FK probes.
alter function private.deletion_scope_before_portable_course_json(text,uuid) set jit to off;
alter function private.deletion_snapshot_before_owned_cascade(text,uuid) set jit to off;
alter function private.deletion_apply_before_owned_cascade(uuid,uuid) set jit to off;

commit;
