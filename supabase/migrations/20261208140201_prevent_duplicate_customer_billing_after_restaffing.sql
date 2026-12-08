begin;

-- A replacement on the same single-position job does not create a second
-- charge for an entirely released, undelivered assignment. Compare retained
-- release and acceptance facts so simultaneous old positions stay independent.
create function private.customer_invoice_staffing_conflict(p_claim_id uuid, p_selected_claim_ids uuid[])
returns boolean language sql stable set search_path = '' as $$
  select exists (
    select 1
    from private.claim_revenue_ledger candidate
    join public.jobs job on job.id = candidate.job_id and job.capacity = 1
    join private.claim_revenue_ledger other
      on other.job_id = candidate.job_id and other.claim_id <> candidate.claim_id
    join public.job_claims source on source.id = case
      when candidate.accepted_at < other.accepted_at then candidate.claim_id else other.claim_id end
    where candidate.claim_id = p_claim_id and source.status = 'cancelled'
      and (other.claim_id = any(p_selected_claim_ids)
        or exists (select 1 from private.accounting_customer_items item where item.claim_id = other.claim_id))
      and exists (select 1 from public.assignment_sessions session where session.claim_id = source.id)
      and not exists (
        select 1 from public.assignment_sessions session where session.claim_id = source.id
          and (session.released_at is null or session.released_at >= session.starts_at
            or session.released_at > greatest(candidate.accepted_at, other.accepted_at))
      )
  )
$$;
revoke all on function private.customer_invoice_staffing_conflict(uuid,uuid[])
  from public, anon, authenticated, service_role;

do $migration$
declare
  definition text;
  anchor text;
begin
  definition := pg_get_functiondef('private.register_customer_invoice(jsonb,uuid)'::regprocedure);
  anchor := $old$ perform 1 from public.job_claims c where c.id=any(ids) order by c.id for update;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer invoice claim lock';
  end if;
  -- Match the assignment writers' job-before-claim order. An exact invoice
  -- receipt still returns before either lock or an eligibility recheck.
  definition := replace(definition, anchor, $new$
 perform 1 from public.jobs job
 where exists (select 1 from public.job_claims claim where claim.id=any(ids) and claim.job_id=job.id)
 order by job.id for update of job;
$new$ || anchor);
  anchor := $old$ if exists(select 1 from private.accounting_customer_items where claim_id=any(ids)) then raise exception 'A customer agreement already has an invoice' using errcode='23505';end if;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer invoice eligibility check';
  end if;
  execute replace(definition, anchor, anchor || $new$
 if exists (
   select 1 from unnest(ids) selected(claim_id)
   where private.customer_invoice_staffing_conflict(selected.claim_id, ids)
 ) then
   raise exception 'customer_staffing_already_billed' using errcode='PT409';
 end if;
$new$);

  definition := pg_get_functiondef('private.accounting_customer_claims()'::regprocedure);
  anchor := $old$where not exists(select 1 from private.accounting_customer_items i where i.claim_id=l.claim_id)$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer invoice candidate lookup';
  end if;
  execute replace(definition, anchor, anchor || $new$
      and not private.customer_invoice_staffing_conflict(l.claim_id, '{}'::uuid[])
$new$);
end;
$migration$;

commit;
