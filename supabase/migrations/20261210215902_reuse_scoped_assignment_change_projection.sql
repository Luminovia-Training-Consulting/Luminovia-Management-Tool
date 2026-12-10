begin;

-- Reuse the current snapshot and authority checks within each authorized
-- candidate. OFFSET 0 keeps this projection after the existing limit and
-- prevents the planner from expanding each value at every reference.
create or replace function private.changeable_assignments_scoped(p_job_id uuid, p_claim_id uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET plan_cache_mode TO 'force_custom_plan'
AS $function$
declare result jsonb;
begin
 if not private.actor_active() then raise exception 'Active login required' using errcode='42501';end if;
 select coalesce(jsonb_agg(jsonb_build_object('claim_id',c.id,'title',j.title,'lecturer_name',p.display_name,'time_zone',j.time_zone,
 'can_price',projection.staff_access and(c.lecturer_id=auth.uid()or private.assignment_change_money_authority(c.id)),'customer_view',not projection.staff_access,'commissioned',exists(select 1 from private.claim_revenue_ledger where claim_id=c.id),
 'schedule_editable',case when j.course_run_id is null then true
   else private.linked_assignment_schedule_editable(j.id,c.id) or projection.shared_schedule end,
 'shared_schedule_only',projection.shared_schedule,
 'shared_commercial_editable',private.has_permission('jobs.manage')
   and projection.shared_schedule
   and private.shared_commercial_window(projection.snapshot),
 'company_change_editable',not projection.staff_access and private.company_assignment_change_eligible(c.id),
 'company_source_version',case when not projection.staff_access then j.lifecycle_version end,
 'customer_price',case when not projection.staff_access then private.company_assignment_change_price(c.id) end,
 'current',private.assignment_change_visible_snapshot(projection.snapshot,not projection.staff_access,c.lecturer_id=auth.uid()or private.has_permission('finance.manage')),
   'can_direct_fee_correct',private.can_correct_assignment_fee(c.id),
   'can_direct_schedule_correct',private.can_correct_assignment_schedule(c.id))
 || case when private.assignment_staff_correction_actor() and projection.staff_access
   and (c.lecturer_id=auth.uid() or private.has_permission('finance.manage'))
   then jsonb_build_object('retirement_candidates',private.linked_retirement_candidates(projection.snapshot))
   else '{}'::jsonb end order by c.created_at desc,c.id),'[]'::jsonb) into result
 from (select c.* from public.job_claims c join public.jobs j on j.id=c.job_id where c.status='confirmed'
 and (p_job_id is null or c.job_id = p_job_id)
 and (p_claim_id is null or c.id = p_claim_id)
 and private.assignment_change_access(c.id)
 and (j.capacity=1 or private.course_schedule_requires_group(j.course_run_id)) and ((not exists(select 1 from public.invoice_items where claim_id=c.id) and not private.assignment_change_customer_invoiced(c.id))
   or (not private.assignment_change_staff_access(c.id) and private.company_assignment_change_eligible(c.id)))
 and exists(select 1 from public.assignment_sessions where claim_id=c.id and released_at is null)
 and (private.course_schedule_requires_group(j.course_run_id)
      or not exists(select 1 from public.assignment_sessions where claim_id=c.id and released_at is null and starts_at<=now()))
 and (not private.course_schedule_requires_group(j.course_run_id)
      or ((private.has_permission('jobs.manage') or not private.assignment_change_staff_access(c.id))
        and private.shared_linked_schedule_editable(j.course_run_id)))
 order by c.created_at desc,c.id limit 250) c
 join public.jobs j on j.id = c.job_id
 join public.profiles p on p.id = c.lecturer_id
 cross join lateral (
   select private.assignment_change_staff_access(c.id) as staff_access,
     private.shared_linked_schedule_editable(j.course_run_id) as shared_schedule,
     private.assignment_change_source(c.id) as snapshot
   offset 0
 ) projection;
 return result;
end;$function$;

commit;
