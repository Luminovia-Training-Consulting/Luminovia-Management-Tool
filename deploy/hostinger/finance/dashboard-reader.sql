-- Install with psql -v finance_reader=dedicated_login -v ON_ERROR_STOP=1.
-- Raw company amounts must never be selectable through PostgREST.
begin;
create or replace view private.dashboard_reader with (security_barrier=true) as
select session_user = :'finance_reader'::name as authorized;

-- Expose only current organisation keys, even when the account holds other roles.
create or replace view private.dashboard_memberships with (security_barrier=true) as
select m.organisation_id
from public.client_organisation_memberships m
join public.organisations o on o.id=m.organisation_id
where (select authorized from private.dashboard_reader)
  and (select private.actor_active()) and (select private.has_role(array['client']))
  and m.user_id=(select auth.uid()) and m.removed_at is null and o.archived_at is null;

create or replace view private.dashboard_company_inputs with (security_barrier=true) as
select o.id as organisation_id,o.name as organisation_name,entry.currency,
       accepted.gross_total_amount,entry.own_only,entry.requested_total
from (
  select r.organisation_id,r.payload->>'currency' as currency,r.job_id,
         r.payload ? 'own_lecturers_only' as own_only,r.payload->>'gross_total_amount' as requested_total
  from private.client_course_requests r where r.status<>'cancelled'
  union all
  select f.organisation_id,f.currency,f.job_id,false,null::text
  from private.job_commission_offers f
  where not exists (select 1 from private.client_course_requests r where r.job_id=f.job_id)
) entry
join public.organisations o on o.id=entry.organisation_id
left join (
  select l.job_id,l.gross_total_amount
  from private.claim_revenue_ledger l
  join public.job_claims c on c.id=l.claim_id and c.status='confirmed'
) accepted on accepted.job_id=entry.job_id
where o.id in (select organisation_id from private.dashboard_memberships);

revoke all on private.dashboard_reader, private.dashboard_memberships, private.dashboard_company_inputs
  from public,anon,authenticated,service_role;
grant select on private.dashboard_reader, private.dashboard_memberships, private.dashboard_company_inputs to authenticated;
commit;
