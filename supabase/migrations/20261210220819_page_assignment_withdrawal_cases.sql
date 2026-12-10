begin;

-- The desk selects open work or completed decisions before applying its cap.
-- Keep the older per-job read and the withdrawal commands unchanged.
create index assignment_withdrawals_desk_order
  on private.assignment_withdrawals ((status = 'pending'), (coalesce(resolved_at, created_at)) desc, id);

create function private.assignment_withdrawal_cases(
  p_history boolean, p_after_at timestamptz default null, p_after_id uuid default null
) returns jsonb language plpgsql stable security definer set search_path = ''
set plan_cache_mode = 'force_custom_plan' as $$
declare
  actor uuid := auth.uid();
  manager boolean := private.has_permission('jobs.manage');
begin
  if not private.actor_active() then
    raise exception 'Authentication required' using errcode = '42501';
  end if;
  if p_history is null or (p_after_at is null) <> (p_after_id is null)
    or not pg_catalog.isfinite(p_after_at) then
    raise exception 'Invalid withdrawal page' using errcode = '22023';
  end if;

  return (
    with selected as materialized (
      select withdrawal.*, coalesce(withdrawal.resolved_at, withdrawal.created_at) as action_at
      from private.assignment_withdrawals withdrawal
      where (withdrawal.status = 'pending') = (not p_history)
        and (withdrawal.lecturer_id = actor or manager)
        and (p_after_at is null
          or coalesce(withdrawal.resolved_at, withdrawal.created_at) < p_after_at
          or (coalesce(withdrawal.resolved_at, withdrawal.created_at) = p_after_at and withdrawal.id > p_after_id))
      order by action_at desc, withdrawal.id
      limit 201
    ), page as materialized (
      select * from selected order by action_at desc, id limit 200
    )
    select jsonb_build_object(
      'items', coalesce((
        select jsonb_agg(jsonb_build_object(
          'id', withdrawal.id, 'claim_id', withdrawal.claim_id, 'job_id', claim.job_id,
          'job_title', job.title, 'lecturer_name', lecturer.display_name, 'status', withdrawal.status,
          'created_at', withdrawal.created_at, 'resolved_at', withdrawal.resolved_at,
          'can_review', manager and withdrawal.lecturer_id <> actor
            and withdrawal.status = 'pending' and claim.status = 'confirmed'
            and not exists (select 1 from public.invoice_items item where item.claim_id = claim.id)
            and coalesce((select min(session.starts_at) from public.assignment_sessions session where session.claim_id = claim.id) > now(), false)
        ) order by withdrawal.action_at desc, withdrawal.id)
        from page withdrawal
        join public.job_claims claim on claim.id = withdrawal.claim_id
        join public.jobs job on job.id = claim.job_id
        join public.profiles lecturer on lecturer.id = withdrawal.lecturer_id
      ), '[]'::jsonb),
      'next_cursor', case when (select count(*) from selected) > 200 then (
        select jsonb_build_object('at', action_at, 'id', id)
        from page order by action_at, id desc limit 1
      ) end
    )
  );
end;
$$;

create function public.assignment_withdrawal_cases(
  p_history boolean, p_after_at timestamptz default null, p_after_id uuid default null
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Withdrawal pages require a JSON request body';
  end if;
  return private.assignment_withdrawal_cases(p_history, p_after_at, p_after_id);
end;
$$;

revoke all on function private.assignment_withdrawal_cases(boolean,timestamptz,uuid),
  public.assignment_withdrawal_cases(boolean,timestamptz,uuid) from public, anon, authenticated, service_role;
grant execute on function private.assignment_withdrawal_cases(boolean,timestamptz,uuid),
  public.assignment_withdrawal_cases(boolean,timestamptz,uuid) to authenticated;

commit;
