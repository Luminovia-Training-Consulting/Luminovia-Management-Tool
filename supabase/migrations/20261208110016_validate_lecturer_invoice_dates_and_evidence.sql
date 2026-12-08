begin;

-- Match the existing reviewed invoice paths: validate real reportable dates
-- and pin the exact clean PDF while the invoice takes ownership of its evidence.
do $migration$
declare
  patch record;
  definition text;
  evidence_locals constant text := ' previous public.invoices; version public.document_versions; document public.documents; normalized';
  evidence_read constant text := $old$ select * into version from public.document_versions where id=p_document_version_id;
 select * into document from public.documents where id=version.document_id;
 if document.id is null or document.owner_id<>auth.uid() or document.deleted_at is not null or document.kind<>'invoice' or document.scope<>'personal' or version.status<>'clean' or version.mime_type<>'application/pdf' or version.sha256 is null then raise exception 'Own clean invoice PDF required' using errcode='42501';end if;$old$;
  locked_evidence_read constant text := $new$ perform 1 from public.documents d join public.document_versions v on v.document_id=d.id
 where v.id=p_document_version_id and d.owner_id=auth.uid() and d.deleted_at is null
   and d.kind='invoice' and d.scope='personal' and v.status='clean'
   and v.mime_type='application/pdf' and v.sha256 is not null for share of d,v;
 if not found then raise exception 'Own clean invoice PDF required' using errcode='42501';end if;$new$;
begin
  for patch in select * from (values
    ('private.submit_invoice_with_session_eligibility(text,uuid[],uuid,date,date,uuid)'::regprocedure,
      '  effective_due := case',
      $new$  if p_issued_on is null or not isfinite(p_issued_on)
    or (p_due_on is not null and not isfinite(p_due_on)) then
    raise exception 'Invalid invoice metadata' using errcode = '22023';
  end if;
  effective_due := case$new$),
    ('private.record_invoice_payment(uuid,numeric,timestamptz,text,uuid)'::regprocedure,
      'or p_paid_at is null or p_paid_at>clock_timestamp()',
      'or p_paid_at is null or not isfinite(p_paid_at) or p_paid_at>clock_timestamp()')
  ) changes(signature,anchor,replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition,patch.anchor)) <> 2 then
      raise exception 'Expected one reviewed lecturer invoice boundary in %',patch.signature;
    end if;
    execute replace(definition,patch.anchor,patch.replacement);
  end loop;

  definition := pg_catalog.pg_get_functiondef(
    'private.submit_invoice_before_session_eligibility(text,uuid[],uuid,date,date,uuid)'::regprocedure);
  if cardinality(string_to_array(definition,evidence_locals)) <> 2 then
    raise exception 'Expected one ordinary invoice evidence declaration';
  end if;
  if cardinality(string_to_array(definition,evidence_read)) <> 2 then
    raise exception 'Expected one ordinary invoice evidence read';
  end if;
  definition := replace(definition,evidence_locals,' previous public.invoices; normalized');
  execute replace(definition,evidence_read,locked_evidence_read);
end;
$migration$;

commit;
