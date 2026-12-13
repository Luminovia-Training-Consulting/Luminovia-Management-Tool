-- Install after dashboard-reader.sql and forecast-reader.sql in the internal edition.
begin;
create or replace view private.staff_finance_reader with (security_barrier=true) as
select p.time_zone from public.profiles p
where p.id=auth.uid() and (select authorized from private.dashboard_reader)
 and (select private.actor_active()) and (select private.has_role(array['admin','management']))
 and (select private.has_permission('finance.manage'))
 and exists(select from private.installation_identity where singleton and edition='internal');

create or replace view private.staff_finance_subjects with (security_barrier=true) as
select p.id,p.display_name from public.profiles p
where exists(select from private.staff_finance_reader)
 and ((p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer')))
 or exists(select from public.job_claims c where c.lecturer_id=p.id and c.status='confirmed')
 or exists(select from public.invoices i where i.user_id=p.id and i.status in ('submitted','approved','paid')));

create or replace view private.staff_finance_sessions with (security_barrier=true) as
select c.lecturer_id,c.id as claim_id,s.starts_at,s.ends_at
from public.job_claims c join public.assignment_sessions s on s.claim_id=c.id and s.lecturer_id=c.lecturer_id
where c.status='confirmed' and s.released_at is null and exists(select from private.staff_finance_reader);

create or replace view private.staff_finance_claims with (security_barrier=true) as
select c.lecturer_id,f.claim_id,f.job_id,f.company_internal,f.currency,f.total_amount,f.revised_total,
 f.starts_at,f.gross_total_amount,f.internal_amount,j.title,private.can_read_job(f.job_id) as visible,
 l.currency as ledger_currency,l.platform_total_amount,a.revised_platform
from private.forecast_claim_inputs f join public.job_claims c on c.id=f.claim_id
join public.jobs j on j.id=f.job_id
left join private.claim_revenue_ledger l on l.claim_id=c.id and (select private.has_permission('finance.gross.read'))
left join lateral (
 select m.platform_total_amount as revised_platform from private.assignment_financial_amendments m
 join private.assignment_amendments v on v.id=m.amendment_id
 where m.claim_id=l.claim_id and m.currency=l.currency order by v.version desc limit 1
) a on true
where exists(select from private.staff_finance_reader);

create or replace view private.staff_finance_repayments with (security_barrier=true) as
select c.lecturer_id,r.received_on,x.currency,r.amount
from private.invoice_series_repayments r join private.invoice_series_corrections x on x.id=r.correction_id
join public.job_claims c on c.id=x.claim_id
where r.voided_at is null and exists(select from private.staff_finance_reader);

revoke all on private.staff_finance_reader, private.staff_finance_subjects, private.staff_finance_sessions,
 private.staff_finance_claims, private.staff_finance_repayments from public,anon,authenticated,service_role;
grant select on private.staff_finance_reader, private.staff_finance_subjects, private.staff_finance_sessions,
 private.staff_finance_claims, private.staff_finance_repayments to authenticated;
commit;
