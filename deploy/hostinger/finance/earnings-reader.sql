-- Optional direct reader only. No writes, financial arithmetic or event triggers.
begin;
create view private.earning_claim_inputs with (security_barrier=true) as
select c.id as claim_id, c.job_id, c.lecturer_id, p.display_name as lecturer_name,
       j.title, customer.customer_name, c.created_at, c.status, c.amount,
       c.rate_unit, c.total_amount, c.currency, amendment.amount as revised_amount,
       amendment.rate_unit as revised_unit, amendment.total_amount as revised_total,
       i.id as invoice_id, i.status as invoice_status, i.total_amount as invoice_total,
       i.series_approval_id is not null as series, a.gross_amount,
       i.exception_approval_id is not null as exceptional,
       review.status as review_status, review.resolution_note
from public.job_claims c
join public.jobs j on j.id=c.job_id and not j.company_internal
join public.profiles p on p.id=c.lecturer_id
left join public.jobs customer on customer.id=j.id and private.can_read_assignment_customer(j.id)
left join public.invoice_items item on item.claim_id=c.id and item.active and not item.interim
left join public.invoices i on i.id=item.invoice_id
left join private.invoice_series_approvals a on a.id=i.series_approval_id
left join lateral (
  select accepted->>'amount' as amount, accepted->>'rate_unit' as rate_unit,
         accepted->>'total_amount' as total_amount
  from private.assignment_amendments where claim_id=c.id and c.status='confirmed'
  order by version desc limit 1
) amendment on true
left join lateral (
  select status, resolution_note from private.invoice_review_requests
  where claim_id=c.id and requested_by=c.lecturer_id
  order by requested_at desc,id desc limit 1
) review on true
where c.status in ('confirmed','cancelled') and (select private.actor_active())
  and ((select private.has_permission('finance.manage'))
       or ((select private.lecturer_actor()) and c.lecturer_id=(select auth.uid())));

create view private.earning_session_inputs with (security_barrier=true) as
select c.id as claim_id, s.starts_at,s.ends_at,s.released_at,x.session_id as superseded
from public.job_claims c
join public.jobs j on j.id=c.job_id and not j.company_internal
join public.assignment_sessions s on s.claim_id=c.id
left join private.assignment_session_supersessions x on x.session_id=s.id
where c.status in ('confirmed','cancelled') and (select private.actor_active())
  and ((select private.has_permission('finance.manage'))
       or ((select private.lecturer_actor()) and c.lecturer_id=(select auth.uid())));

create view private.earning_plan_inputs with (security_barrier=true) as
select c.id as claim_id,s.id as session_id
from public.job_claims c
join public.jobs j on j.id=c.job_id and not j.company_internal
join public.job_sessions s on s.job_id=c.job_id
where c.status in ('confirmed','cancelled') and (select private.actor_active())
  and ((select private.has_permission('finance.manage'))
       or ((select private.lecturer_actor()) and c.lecturer_id=(select auth.uid())));

revoke all on private.earning_claim_inputs, private.earning_session_inputs,
  private.earning_plan_inputs from public,anon,authenticated,service_role;
grant select on private.earning_claim_inputs, private.earning_session_inputs,
  private.earning_plan_inputs to authenticated;
commit;
