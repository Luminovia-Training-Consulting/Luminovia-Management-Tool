begin;

alter table private.client_course_requests add column publication_options jsonb;

do $migration$
declare
  definition text;
  anchor text;
begin
  definition := pg_get_functiondef('private.create_commission_job(uuid,jsonb,numeric,uuid)'::regprocedure);
  anchor := $old$ if found and previous.creation_options is distinct from options then raise exception 'Request operation idempotency conflict' using errcode='22023';end if;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected commission creation receipt';
  end if;
  definition := replace(definition, anchor, anchor || $new$
 if previous.job_id is not null then return previous.job_id;end if;$new$);
  anchor := $old$ if previous.job_id is not null and exists(select 1 from public.jobs where id=job and status<>desired_status) then raise exception 'Publication idempotency conflict' using errcode='22023';end if;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected commission creation state check';
  end if;
  execute replace(definition, anchor, '');

  definition := pg_get_functiondef('private.publish_client_request(uuid,numeric,text,boolean,timestamptz)'::regprocedure);
  anchor := $old$session_id uuid; s jsonb; company_internal boolean;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected publication variables';
  end if;
  definition := replace(definition, anchor, anchor || ' receipt_options jsonb;');
  anchor := $old$ if p_terms is null or length(trim(p_terms)) not between 1 and 12000 or p_requires_contract is null or (p_claim_deadline is not null and (not isfinite(p_claim_deadline) or p_claim_deadline<=clock_timestamp())) then raise exception 'Valid lecturer terms required' using errcode='22023';end if;
 if r.job_id is not null then
  select * into j from public.jobs where id=r.job_id;
  if j.terms is distinct from p_terms or j.requires_contract is distinct from p_requires_contract or j.claim_deadline is distinct from p_claim_deadline or r.published_platform_percent is distinct from p_platform_percent or (not company_internal and not exists(select 1 from private.job_commission_offers o where o.job_id=j.id and o.pricing_mode='role_split')) then raise exception 'Publication idempotency conflict' using errcode='22023';end if;return r.job_id;
 end if;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer publication receipt check';
  end if;
  definition := replace(definition, anchor, $new$
 if p_terms is null or length(trim(p_terms)) not between 1 and 12000 or p_requires_contract is null
   or (p_claim_deadline is not null and not isfinite(p_claim_deadline)) then
   raise exception 'Valid lecturer terms required' using errcode='22023';
 end if;
 receipt_options := jsonb_build_object(
   'terms', p_terms, 'requires_contract', p_requires_contract,
   'platform_percent', p_platform_percent, 'claim_deadline_epoch', extract(epoch from p_claim_deadline)
 );
 if r.job_id is not null then
  if r.publication_options is not null then
   if r.publication_options is distinct from receipt_options then
     raise exception 'Publication idempotency conflict' using errcode='22023';
   end if;
  else
   -- Historical publications did not record their original mutable fields.
   select * into j from public.jobs where id=r.job_id;
   if j.terms is distinct from p_terms or j.requires_contract is distinct from p_requires_contract
     or j.claim_deadline is distinct from p_claim_deadline or r.published_platform_percent is distinct from p_platform_percent
     or (not company_internal and not exists(
       select 1 from private.job_commission_offers o where o.job_id=j.id and o.pricing_mode='role_split'
     )) then raise exception 'Publication idempotency conflict' using errcode='22023';end if;
  end if;
  return r.job_id;
 end if;
 if p_claim_deadline is not null and (
   p_claim_deadline <= clock_timestamp() or p_claim_deadline > (
     select min((session->>'starts_at')::timestamptz)
     from jsonb_array_elements(r.payload->'sessions') session
   )
 ) then raise exception 'Deadline must precede the first future session' using errcode='22023';end if;$new$);
  anchor := $old$update private.client_course_requests set status='published',job_id=job,published_platform_percent=p_platform_percent where id=r.id;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer publication write';
  end if;
  execute replace(definition, anchor, $new$update private.client_course_requests
   set status='published',job_id=job,published_platform_percent=p_platform_percent,
       publication_options=receipt_options where id=r.id;$new$);
end;
$migration$;

commit;
