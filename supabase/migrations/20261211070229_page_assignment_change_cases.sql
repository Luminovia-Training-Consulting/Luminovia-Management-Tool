begin;

-- Keep the existing exact detail and compatibility reads. The desk and scoped
-- order histories need only the facts displayed on their case cards.
create function private.assignment_change_cases_page(
  p_history boolean, p_after_at timestamptz default null, p_after_id uuid default null,
  p_job_id uuid default null, p_claim_id uuid default null, p_company_only boolean default false
) returns jsonb language plpgsql stable security definer set search_path = ''
set plan_cache_mode = 'force_custom_plan' as $$
declare
  actor uuid := auth.uid();
  manager boolean := private.has_permission('jobs.manage');
begin
  if not private.actor_active() then
    raise exception 'Active login required' using errcode = '42501';
  end if;
  if (p_after_at is null) <> (p_after_id is null)
    or not pg_catalog.isfinite(p_after_at) or p_company_only is null
    or (p_history is null and p_job_id is null and p_claim_id is null) then
    raise exception 'Invalid assignment change page' using errcode = '22023';
  end if;

  return (
    with selected as materialized (
      select request.*
      from private.assignment_change_requests request
      where (p_history is null or (request.status in ('applied', 'rejected', 'withdrawn')) = p_history)
        and (p_claim_id is null or request.claim_id = p_claim_id)
        and (p_job_id is null or (request.original->>'job_id' = p_job_id::text and exists (
          select 1 from public.job_claims claim where claim.id = request.claim_id and claim.job_id = p_job_id
        )))
        and (not coalesce(p_company_only, false) or request.company_review_patch is not null)
        and (p_after_at is null or (request.created_at <= p_after_at
          and (request.created_at < p_after_at or request.id > p_after_id)))
        -- Either own the request, own its current claim or have staff access.
        -- The authoritative row predicate then rechecks roles and membership.
        and (manager or request.requester_id = actor or request.claim_id in (
          select claim.id from public.job_claims claim where claim.lecturer_id = actor
        ))
        and private.assignment_change_row_visible(request)
        and (request.requester_id = actor or private.assignment_change_staff_access(request.claim_id))
      order by request.created_at desc, request.id
      limit 41
    ), page as materialized (
      -- Project only the displayed rows; the extra row establishes the cursor.
      select * from selected order by created_at desc, id limit 40
    )
    select jsonb_build_object(
      'items', coalesce((
        select jsonb_agg(jsonb_build_object(
          'id', request.id, 'claim_id', request.claim_id, 'status', request.status,
          'reason', request.reason, 'created_at', request.created_at,
          'original', jsonb_build_object(
            'job_id', request.original->'job_id', 'title', request.original->'title',
            'time_zone', request.original->'time_zone'),
          'proposed', jsonb_build_object('cancel', request.proposed->'cancel'),
          'awaiting_coordination', request.status = 'submitted' and private.assignment_change_pending_coordination(request),
          'shared_schedule_only', scope.is_shared,
          'shared_schedule', case when request.shared_schedule_group_id is not null
            then private.shared_schedule_progress(request.shared_schedule_group_id) end,
          'lecturer_name', lecturer.display_name
        ) || case when request.company_review_patch is not null
          then jsonb_build_object('review_mode', 'management') else '{}'::jsonb end
          order by request.created_at desc, request.id)
        from page request
        cross join lateral (
          select request.shared_schedule_group_id is not null
            or private.shared_linked_schedule_editable((request.original->>'course_run_id')::uuid) as is_shared
          offset 0
        ) scope
        left join public.profiles lecturer on lecturer.id = request.lecturer_id
          and scope.is_shared and private.assignment_change_staff_access(request.claim_id)
      ), '[]'::jsonb),
      'next_cursor', case when (select count(*) from selected) > 40 then (
        select jsonb_build_object('at', created_at, 'id', id)
        from page order by created_at, id desc limit 1
      ) end
    )
  );
end;
$$;

create function public.assignment_change_cases_page(
  p_history boolean, p_after_at timestamptz default null, p_after_id uuid default null,
  p_job_id uuid default null, p_claim_id uuid default null, p_company_only boolean default false
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Assignment change pages require a JSON request body';
  end if;
  return private.assignment_change_cases_page(
    p_history, p_after_at, p_after_id, p_job_id, p_claim_id, p_company_only
  );
end;
$$;

revoke all on function private.assignment_change_cases_page(boolean,timestamptz,uuid,uuid,uuid,boolean),
  public.assignment_change_cases_page(boolean,timestamptz,uuid,uuid,uuid,boolean)
  from public, anon, authenticated, service_role;
grant execute on function private.assignment_change_cases_page(boolean,timestamptz,uuid,uuid,uuid,boolean),
  public.assignment_change_cases_page(boolean,timestamptz,uuid,uuid,uuid,boolean)
  to authenticated;

notify pgrst, 'reload schema';
commit;
