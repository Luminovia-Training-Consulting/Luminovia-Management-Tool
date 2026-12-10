begin;

-- Keep one eligibility and finance projection for both the picker and an
-- exact course/assignment link. Match the link before the list limit.
create function private.changeable_assignments_scoped(p_job_id uuid, p_claim_id uuid)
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
 'can_price',private.assignment_change_staff_access(c.id)and(c.lecturer_id=auth.uid()or private.assignment_change_money_authority(c.id)),'customer_view',not private.assignment_change_staff_access(c.id),'commissioned',exists(select 1 from private.claim_revenue_ledger where claim_id=c.id),
 'schedule_editable',case when j.course_run_id is null then true
   else private.linked_assignment_schedule_editable(j.id,c.id) or private.shared_linked_schedule_editable(j.course_run_id) end,
 'shared_schedule_only',private.shared_linked_schedule_editable(j.course_run_id),
 'shared_commercial_editable',private.has_permission('jobs.manage')
   and private.shared_linked_schedule_editable(j.course_run_id)
   and private.shared_commercial_window(private.assignment_change_source(c.id)),
 'company_change_editable',not private.assignment_change_staff_access(c.id) and private.company_assignment_change_eligible(c.id),
 'company_source_version',case when not private.assignment_change_staff_access(c.id) then j.lifecycle_version end,
 'customer_price',case when not private.assignment_change_staff_access(c.id) then private.company_assignment_change_price(c.id) end,
 'current',private.assignment_change_visible_snapshot(private.assignment_change_source(c.id),not private.assignment_change_staff_access(c.id),c.lecturer_id=auth.uid()or private.has_permission('finance.manage')),
   'can_direct_fee_correct',private.can_correct_assignment_fee(c.id),
   'can_direct_schedule_correct',private.can_correct_assignment_schedule(c.id))
 || case when private.assignment_staff_correction_actor() and private.assignment_change_staff_access(c.id)
   and (c.lecturer_id=auth.uid() or private.has_permission('finance.manage'))
   then jsonb_build_object('retirement_candidates',private.linked_retirement_candidates(private.assignment_change_source(c.id)))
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
 order by c.created_at desc,c.id limit 250)c join public.jobs j on j.id=c.job_id join public.profiles p on p.id=c.lecturer_id;
 return result;
end;$function$;

create or replace function private.changeable_assignments() returns jsonb
language sql stable security definer set search_path = '' as $$
  select private.changeable_assignments_scoped(null, null);
$$;

create function public.changeable_assignments_for_link(p_job_id uuid, p_claim_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select case when p_job_id is null and p_claim_id is null then '[]'::jsonb
    else private.changeable_assignments_scoped(p_job_id, p_claim_id) end;
$$;

revoke all on function private.changeable_assignments_scoped(uuid,uuid),
  public.changeable_assignments_for_link(uuid,uuid) from public, anon, authenticated, service_role;
grant execute on function private.changeable_assignments_scoped(uuid,uuid),
  public.changeable_assignments_for_link(uuid,uuid) to authenticated;

-- Filter the desk before expanding snapshots and applying the page limit.
create index assignment_changes_open_created on private.assignment_change_requests (created_at desc, id)
  where status not in ('applied', 'rejected', 'withdrawn');
create index assignment_changes_history_created on private.assignment_change_requests (created_at desc, id)
  where status in ('applied', 'rejected', 'withdrawn');

create function private.assignment_changes_read(p_id uuid, p_history boolean)
returns jsonb language plpgsql stable security definer set search_path = ''
set plan_cache_mode = 'force_custom_plan' as $$
begin
  if not private.actor_active() then
    raise exception 'Active login required' using errcode = '42501';
  end if;
  if p_id is not null then
    return jsonb_build_array(private.assignment_change_projection(p_id));
  end if;
  return coalesce((
    select jsonb_agg(private.assignment_change_projection(r.id) order by r.created_at desc, r.id)
    from (
      select candidate.id, candidate.created_at
      from private.assignment_change_requests candidate
      where (p_history is null or (candidate.status in ('applied', 'rejected', 'withdrawn')) = p_history)
        and private.assignment_change_row_visible(candidate)
      order by candidate.created_at desc, candidate.id
      limit 250
    ) r
  ), '[]'::jsonb);
end;
$$;

create or replace function private.assignment_changes(p_id uuid default null)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.assignment_changes_read(p_id, null);
$$;

create function private.assignment_changes_desk(p_id uuid, p_history boolean)
returns jsonb language sql stable security definer set search_path = '' as $$
  select coalesce(jsonb_agg(
    entry.value || jsonb_build_object('lecturer_name', lecturer.display_name)
    order by entry.ordinality), '[]'::jsonb)
  from jsonb_array_elements(private.assignment_changes_read(p_id, p_history)) with ordinality entry
  left join public.profiles lecturer
    on lecturer.id = (entry.value->>'lecturer_id')::uuid
    and entry.value->>'shared_schedule_only' = 'true'
    and entry.value->>'customer_view' = 'false';
$$;

create or replace function private.assignment_changes_overview(p_id uuid)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.assignment_changes_desk(p_id, null);
$$;

create function public.assignment_changes_for_view(p_history boolean)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.assignment_changes_desk(null, coalesce(p_history, false));
$$;

revoke all on function private.assignment_changes_read(uuid,boolean),
  private.assignment_changes_desk(uuid,boolean), public.assignment_changes_for_view(boolean)
  from public, anon, authenticated, service_role;
grant execute on function private.assignment_changes_desk(uuid,boolean),
  public.assignment_changes_for_view(boolean) to authenticated;

notify pgrst, 'reload schema';
commit;
