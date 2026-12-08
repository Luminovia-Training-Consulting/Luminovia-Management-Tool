begin;

-- Account and company deletion expands foreign keys to discover owned records.
-- A support ticket or original enquiry is an independent case. Append-only
-- evidence cannot be removed by the worker. Leave these relations outside the
-- owned graph so the existing foreign-key scan reports them before consent.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.deletion_scope_before_wiki_course_templates(text,uuid)'::regprocedure);
  patch record;
begin
  for patch in select * from (values
    ($old$declare result $old$, $new$declare parent_present boolean; result $new$),
    ($old$parent_pred=private.deletion_selector(result,entry->>'table');$old$,
     $new$parent_pred=private.deletion_selector(result,entry->>'table');
  -- An empty branch still contributes its relation names and zero counts.
  -- Its child predicates cannot match in this reviewed statement snapshot.
  execute format('select exists(select 1 from %s x where %s)',
    entry->>'table',parent_pred) into parent_present;$new$),
    ($old$if ref.child='public.audit_events' or ref.conrelid=ref.confrelid then continue;end if;$old$,
     $new$if ref.child in ('public.audit_events','private.support_tickets','private.website_enquiries')
     or ref.conrelid=ref.confrelid then continue;end if;
   if exists (
    select from pg_catalog.pg_trigger trigger_row
    where trigger_row.tgrelid=ref.conrelid and trigger_row.tgenabled in ('O','A')
      and (trigger_row.tgtype & 11)=11
      and trigger_row.tgfoid in (
       'private.immutable_delivery_evidence()'::regprocedure,
       'private.immutable_assignment_amendment()'::regprocedure,
       'private.immutable_accounting_record()'::regprocedure)
   ) then continue;end if;$new$),
    ($old$pred=format('exists(select 1 from %s %s where (%s) and %s)',entry->>'table',parent_alias,replace(parent_pred,'x.',parent_alias||'.'),join_sql);$old$,
     $new$pred=case when parent_present then format('exists(select 1 from %s %s where (%s) and %s)',entry->>'table',parent_alias,replace(parent_pred,'x.',parent_alias||'.'),join_sql) else 'false' end;$new$)
  ) as changes(before_code, after_code) loop
    if cardinality(string_to_array(definition,patch.before_code)) <> 2 then
      raise exception 'Expected the reviewed account and organisation deletion scope';
    end if;
    definition := replace(definition,patch.before_code,patch.after_code);
  end loop;
  execute definition;
end;
$migration$;

-- The catalogue of generated FK joins is evaluated once per review. LLVM
-- compilation costs more than executing these short-lived reviewed selectors.
alter function private.deletion_scope_before_wiki_course_templates(text,uuid)
  set jit to off;

commit;
