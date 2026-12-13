-- Optional SQLx data sources. Gross amounts require the existing gross-read
-- permission independently of whether a caller can manage ordinary invoices.
begin;
create view private.commission_claim_inputs with (security_barrier=true) as
select j.id as job_id, j.title, j.status, j.capacity, j.time_zone, j.rate_unit,
       j.currency as job_currency, j.amount as job_rate, j.total_amount as job_total,
       f.job_id as offer_id, coalesce(f.organisation_id,r.organisation_id) as organisation_id,
       coalesce(o.name,j.customer_name) as organisation_name,
       f.currency as offer_currency, f.gross_amount as offer_rate, f.gross_total_amount as offer_total,
       f.platform_percent as offer_percent, f.platform_total_amount as offer_platform,
       f.lecturer_net_amount as offer_net, f.lecturer_net_total_amount as offer_net_total,
       f.platform_share_per_teaching_day as daily,
       c.id as claim_id,c.currency as claim_currency,c.amount as claim_rate,c.total_amount as claim_total,
       coalesce(l.lecturer_id,c.lecturer_id) as lecturer_id,p.display_name as lecturer_name,
       coalesce(l.accepted_at,c.created_at) as accepted_at,
       l.currency as ledger_currency,l.gross_amount as ledger_rate,l.gross_total_amount as ledger_total,
       l.platform_percent as ledger_percent,l.platform_total_amount as ledger_platform,
       l.lecturer_net_amount as ledger_net,l.lecturer_net_total_amount as ledger_net_total,
       revision.rate as revised_rate, revision.total as revised_total,
       a.platform_percent as revised_percent,a.platform_total_amount as revised_platform,
       a.lecturer_net_amount as revised_net,a.lecturer_net_total_amount as revised_net_total
from public.jobs j
left join private.job_commission_offers f on f.job_id=j.id
left join public.course_runs r on r.id=j.course_run_id
left join public.organisations o on o.id=coalesce(f.organisation_id,r.organisation_id)
left join private.claim_revenue_ledger l on l.job_id=f.job_id and exists (
  select 1 from public.job_claims active where active.id=l.claim_id and active.status='confirmed'
)
left join public.job_claims c on c.job_id=j.id and c.status='confirmed'
  and (f.job_id is null or c.id=l.claim_id)
left join public.profiles p on p.id=coalesce(l.lecturer_id,c.lecturer_id)
left join lateral (
  select accepted->>'amount' as rate, accepted->>'total_amount' as total
  from private.assignment_amendments where claim_id=c.id order by version desc limit 1
) revision on true
left join lateral (
  select m.platform_percent,m.platform_total_amount,m.lecturer_net_amount,m.lecturer_net_total_amount
  from private.assignment_financial_amendments m
  join private.assignment_amendments v on v.id=m.amendment_id
  where m.claim_id=c.id order by v.version desc limit 1
) a on true
where not j.company_internal and (select private.has_permission('finance.gross.read'));

create view private.commission_slot_inputs with (security_barrier=true) as
select s.job_id,s.id,s.starts_at,s.ends_at
from public.job_sessions s join public.jobs j on j.id=s.job_id
where not j.company_internal and (select private.has_permission('finance.gross.read'));
revoke all on private.commission_claim_inputs, private.commission_slot_inputs
  from public,anon,authenticated,service_role;
grant select on private.commission_claim_inputs, private.commission_slot_inputs to authenticated;
commit;
