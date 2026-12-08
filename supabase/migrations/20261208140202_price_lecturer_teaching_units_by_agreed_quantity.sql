begin;

do $migration$
declare
  definition text := pg_get_functiondef('private.lecturer_job_quote_before_training_components(uuid,uuid)'::regprocedure);
  anchor text := $old$      when job_row.rate_unit = 'per_day' then teaching_days$old$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected lecturer quote quantity calculation';
  end if;
  execute replace(definition, anchor, anchor || $new$
      when job_row.rate_unit = 'per_teaching_unit' then
        offer_row.gross_total_amount / nullif(offer_row.gross_amount, 0)$new$);
end;
$migration$;

-- Retire quotes which may still be accepted, including offers that can reopen.
-- Existing claims and their financial snapshots keep the original agreement.
update public.jobs job
set terms_version = job.terms_version + 1
from private.job_commission_offers offer
where job.id = offer.job_id and job.rate_unit = 'per_teaching_unit'
  and offer.pricing_mode = 'role_split' and offer.platform_percent_override is null
  and exists (select 1 from public.job_sessions session where session.job_id = job.id)
  and not exists (
    select 1 from public.job_sessions session
    where session.job_id = job.id and session.starts_at <= statement_timestamp()
  );

commit;
