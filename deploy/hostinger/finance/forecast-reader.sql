-- Install after dashboard-reader.sql with the same restricted connection login.
begin;
create or replace view private.forecast_claim_inputs with (security_barrier=true) as
select c.id as claim_id, c.job_id, j.course_run_id, j.company_internal, c.currency,
       c.total_amount, a.revised_total, s.starts_at, l.gross_total_amount, i.amount as internal_amount
from public.job_claims c
join public.jobs j on j.id=c.job_id
cross join lateral (
  select starts_at from public.assignment_sessions
  where claim_id=c.id and released_at is null order by starts_at limit 1
) s
left join lateral (
  select accepted->>'total_amount' as revised_total from private.assignment_amendments
  where claim_id=c.id order by version desc limit 1
) a on true
left join private.claim_revenue_ledger l on l.claim_id=c.id
  and (select private.has_permission('finance.gross.read'))
left join private.internal_course_revenue i on i.job_id=c.job_id and j.company_internal
  and (select private.has_permission('finance.gross.read'))
where c.status='confirmed' and (select authorized from private.dashboard_reader)
  and (select private.actor_active()) and (select private.has_permission('finance.manage'));

create or replace view private.forecast_payment_inputs with (security_barrier=true) as
select paid_at, currency, amount from public.payment_records
where voided_at is null and (select authorized from private.dashboard_reader)
  and (select private.actor_active()) and (select private.has_permission('finance.manage'));
revoke all on private.forecast_claim_inputs, private.forecast_payment_inputs
  from public,anon,authenticated,service_role;
grant select on private.forecast_claim_inputs, private.forecast_payment_inputs to authenticated;
-- These rows are available only inside the dedicated, MFA-checked reader.
-- The service returns aggregate projections and redacts gross fields.
create or replace view private.forecast_offer_inputs with (security_barrier=true) as
select j.id as job_id, j.capacity, j.currency, j.rate_unit, j.total_amount, j.time_zone,
       j.claim_deadline, first_slot.starts_at, f.pricing_mode, f.gross_amount as offer_rate,
       f.gross_total_amount as offer_total, f.platform_share_fixed_total as fixed,
       f.platform_share_per_teaching_day as daily, f.platform_percent_override, f.regular_percent
from public.jobs j
cross join lateral (select starts_at from public.job_sessions where job_id=j.id order by starts_at limit 1) first_slot
left join private.job_commission_offers f on f.job_id=j.id
where j.status='published' and (select authorized from private.dashboard_reader)
  and (select private.actor_active()) and (select private.has_permission('finance.manage'));

create or replace view private.forecast_positions with (security_barrier=true) as
select c.job_id from public.job_claims c where c.status='confirmed'
  and (select authorized from private.dashboard_reader)
  and (select private.actor_active()) and (select private.has_permission('finance.manage'));

create or replace view private.forecast_schedule with (security_barrier=true) as
select s.job_id,s.starts_at,s.ends_at from public.job_sessions s
where (select authorized from private.dashboard_reader)
  and (select private.actor_active()) and (select private.has_permission('finance.manage'));

create or replace view private.forecast_request_inputs with (security_barrier=true) as
select payload->>'currency' as currency, payload->>'gross_total_amount' as amount,
       payload->'sessions' as sessions from private.client_course_requests
where job_id is null and status='submitted' and (select authorized from private.dashboard_reader)
  and (select private.actor_active()) and (select private.has_permission('finance.manage'))
  and (select private.has_permission('finance.gross.read'));
revoke all on private.forecast_offer_inputs,private.forecast_positions,private.forecast_schedule,
  private.forecast_request_inputs from public,anon,authenticated,service_role;
grant select on private.forecast_offer_inputs,private.forecast_positions,private.forecast_schedule,
  private.forecast_request_inputs to authenticated;
commit;
