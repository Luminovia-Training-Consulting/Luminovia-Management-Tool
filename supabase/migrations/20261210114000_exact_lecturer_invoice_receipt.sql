begin;

-- Apply the exact receipt filter before loading its document and payments.
-- Both readers keep one financial projection and the original page contract.
do $migration$
declare
  definition text := pg_get_functiondef('private.invoice_records(boolean,integer,timestamptz,uuid)'::regprocedure);
  signature constant text := 'p_before_id uuid)';
  owner_scope constant text := '    where (p_all or i.user_id = auth.uid())';
begin
  if cardinality(string_to_array(definition, signature)) <> 2
    or cardinality(string_to_array(definition, owner_scope)) <> 2 then
    raise exception 'Expected the scoped lecturer invoice projection';
  end if;
  definition := replace(definition, signature, 'p_before_id uuid, p_invoice_id uuid)');
  execute replace(definition, owner_scope, owner_scope || E'\n      and (p_invoice_id is null or i.id = p_invoice_id)');
end;
$migration$;

create or replace function private.invoice_records(
  p_all boolean, p_page_limit integer, p_before_at timestamptz, p_before_id uuid
)
returns table(
  id uuid, user_id uuid, user_name text, number text, issued_on date,
  due_on date, currency text, total_amount numeric, paid_amount numeric,
  status text, document_id uuid, document_version_id uuid, claim_ids uuid[],
  created_at timestamptz, note text, paid_at timestamptz, labels text[]
)
language sql stable security definer set search_path = '' as $$
  select * from private.invoice_records(p_all, p_page_limit, p_before_at, p_before_id, null);
$$;

create function public.invoice_record(p_invoice_id uuid, p_all boolean default false)
returns table(
  id uuid, user_id uuid, user_name text, number text, issued_on date,
  due_on date, currency text, total_amount numeric, paid_amount numeric,
  status text, document_id uuid, document_version_id uuid, claim_ids uuid[],
  created_at timestamptz, note text, paid_at timestamptz, labels text[]
)
language sql stable security invoker set search_path = '' as $$
  select * from private.invoice_records(coalesce(p_all, false), 1, null, null, p_invoice_id)
  where p_invoice_id is not null;
$$;

revoke all on function private.invoice_records(boolean,integer,timestamptz,uuid,uuid),
  public.invoice_record(uuid,boolean) from public, anon, authenticated, service_role;
grant execute on function private.invoice_records(boolean,integer,timestamptz,uuid,uuid),
  public.invoice_record(uuid,boolean) to authenticated;

notify pgrst, 'reload schema';
commit;
