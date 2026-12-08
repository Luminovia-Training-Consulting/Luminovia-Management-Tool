begin;

-- Administrative date and offer times are typed instants. Session-formatting
-- settings cannot change the identity of a reviewed course copy.
alter function private.copy_training_course(uuid,text,jsonb,text,uuid) set timezone to 'UTC';

do $$
declare definition text := pg_get_functiondef('private.claim_job_base(uuid,uuid,integer)'::regprocedure);
declare write_start constant text := ' insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version,contract_id)';
begin
  if strpos(definition, write_start) = 0 or strpos(definition, 'j.claim_deadline<=now()') = 0
    or strpos(definition, 'starts_at<=now()') = 0 then
    raise exception 'Unexpected claim cutoff or assignment insertion';
  end if;
  definition := replace(definition, 'j.claim_deadline<=now()', 'j.claim_deadline<=clock_timestamp()');
  definition := replace(definition, 'starts_at<=now()', 'starts_at<=clock_timestamp()');
  execute replace(definition, write_start, $check$
 if (j.claim_deadline is not null and j.claim_deadline <= clock_timestamp())
   or exists (select 1 from public.job_sessions where job_id = j.id and starts_at <= clock_timestamp()) then
  return jsonb_build_object('status','unavailable');
 end if;
$check$ || write_start);
end;
$$;

commit;
