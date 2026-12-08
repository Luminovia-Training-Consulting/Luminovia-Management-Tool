-- Refresh the least recently scanned devices without waiting on a device edit.
begin;

create or replace function private.refresh_push_reminders(p_limit integer default 100)
returns integer language plpgsql security definer set search_path = '' as $$
declare
  account_id uuid;
  affected integer;
  total integer := 0;
begin
  perform private.require_email_worker();
  if p_limit is null or p_limit not between 1 and 100 then
    raise exception 'Invalid reminder batch' using errcode = '22023';
  end if;
  if not (select enabled from private.push_configuration) then return 0; end if;

  -- Lock one preference row per recipient so competing batches do not both
  -- generate their reminders. Device edits can still proceed independently.
  for account_id in
    select preferences.user_id from private.notification_preferences preferences
    join public.profiles profile on profile.id = preferences.user_id and profile.active
    cross join lateral (
      select device.last_reminder_scan_at from private.push_subscriptions device
      where device.user_id = preferences.user_id and device.active and device.expires_at > now()
        and (device.last_reminder_scan_at is null or device.last_reminder_scan_at <= now() - interval '15 minutes')
      order by device.last_reminder_scan_at nulls first, device.id limit 1
    ) oldest
    where preferences.reminders
    order by oldest.last_reminder_scan_at nulls first, preferences.user_id
    for update of preferences skip locked limit p_limit
  loop
    with claimed as (
      select id from private.push_subscriptions
      where user_id = account_id and active and expires_at > now()
        and (last_reminder_scan_at is null or last_reminder_scan_at <= now() - interval '15 minutes')
      order by id for update skip locked
    )
    update private.push_subscriptions device set last_reminder_scan_at = now()
      from claimed where device.id = claimed.id;
    get diagnostics affected = row_count;
    if affected = 0 then continue; end if;

    insert into public.notifications(user_id,kind,resource_id)
    select account_id,'session_reminder',session.id
      from public.assignment_sessions session join public.job_claims claim on claim.id = session.claim_id
      where claim.lecturer_id = account_id and claim.status = 'confirmed' and session.released_at is null
        and session.starts_at > now() and session.starts_at <= now() + interval '24 hours'
      order by session.starts_at, session.id limit 200 on conflict do nothing;
    get diagnostics affected = row_count;
    total := total + affected;
    insert into public.notifications(user_id,kind,resource_id)
    select account_id,'contract_expiring',contract.id from public.contracts contract
      where contract.user_id = account_id and contract.status = 'active' and contract.revoked_at is null
        and contract.effective_from <= now() and contract.expires_at > now() and contract.expires_at <= now() + interval '30 days'
      order by contract.expires_at, contract.id limit 200 on conflict do nothing;
    get diagnostics affected = row_count;
    total := total + affected + private.generate_due_work_notifications(account_id);
  end loop;
  return total;
end;
$$;

commit;
