begin;

-- Keep the review queue limited to current, clean, unregistered PDFs.
-- Registration is the staff decision. An upload or a receipt alone grants nothing.
do $migration$
declare
  candidate text := pg_get_functiondef('private.contract_registration_candidates(uuid)'::regprocedure);
  register_pdf text := pg_get_functiondef('private.register_executed_contract(uuid,text,uuid,timestamptz,timestamptz,text,uuid,uuid)'::regprocedure);
  gate constant text := $old$if not private.has_permission('contracts.manage') then$old$;
  staff_gate constant text := $new$if not private.has_permission('contracts.manage') or not exists (
    select from public.user_roles where user_id=auth.uid() and role in ('admin','management')
  ) then$new$;
begin
  if position(gate in candidate)=0 or position(gate in register_pdf)=0
     or position('order by d.created_at' in candidate)=0
     or position('if document.id is null' in register_pdf)=0 then
    raise exception 'Unexpected contract review definitions';
  end if;
  execute replace(replace(candidate,gate,staff_gate),'order by d.created_at',
    $new$and not exists (select from public.contracts registered where registered.document_version_id=v.id)
    order by d.created_at$new$);
  -- Revalidate after the existing per-person lock and idempotent retry check.
  execute replace(replace(register_pdf,gate,staff_gate),'if document.id is null',
    $new$if not exists (select from private.contract_registration_candidates(p_user_id) candidate
      where candidate.version_id=p_document_version_id) or document.id is null$new$);
end;
$migration$;

commit;
