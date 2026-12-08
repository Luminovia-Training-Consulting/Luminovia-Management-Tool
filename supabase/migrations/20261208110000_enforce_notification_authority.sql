begin;

-- Use the same current receipt scope as inbox and direct RLS reads for every
-- account. A selected batch stays atomic if its visible rows change.
create or replace function private.mark_notifications(
  p_ids uuid[] default null, p_all_before timestamptz default null,
  p_read boolean default true
) returns integer language plpgsql security definer set search_path = ''
as $$
declare result integer;
begin
  if not private.learning_actor() then
    raise exception 'Account inactive' using errcode = '42501';
  end if;
  if (select edition from private.installation_identity) <> 'internal' then
    perform private.lock_academy_course_access();
  end if;
  if p_read is null or ((p_ids is null) = (p_all_before is null)) or
     (p_ids is not null and (
       cardinality(p_ids) not between 1 and 100 or
       exists (select 1 from unnest(p_ids) value where value is null) or
       cardinality(p_ids) <> (select count(distinct value) from unnest(p_ids) value)
     )) or
     (p_all_before is not null and
       (not isfinite(p_all_before) or p_all_before > clock_timestamp())) then
    raise exception 'Invalid read-state request' using errcode = '22023';
  end if;
  if p_ids is not null and (
    select count(*) from public.notifications notification
    where notification.id = any(p_ids) and notification.user_id = auth.uid()
      and private.notification_currently_visible(notification.kind, notification.resource_id)
  ) <> cardinality(p_ids) then
    raise exception 'Notification access denied' using errcode = '42501';
  end if;
  update public.notifications notification
  set read_at = case when p_read then coalesce(notification.read_at, now()) else null end
  where notification.user_id = auth.uid() and
    ((p_ids is not null and notification.id = any(p_ids)) or
      (p_all_before is not null and notification.created_at <= p_all_before))
    and private.notification_currently_visible(notification.kind, notification.resource_id);
  get diagnostics result = row_count;
  if p_ids is not null and result <> cardinality(p_ids) then
    raise exception 'Notification access denied' using errcode = '42501';
  end if;
  return result;
end;
$$;

-- Retained claim/contract receipts need no live destination. Delivery still
-- requires the recipient's current operational access. Reuse actor_active
-- under the same temporary recipient context as other delivery checks.
create or replace function private.notification_delivery_allowed(
  p_user uuid, p_kind text, p_resource uuid
) returns boolean language plpgsql volatile security definer set search_path = ''
as $$
declare
  previous_claims text := current_setting('request.jwt.claims', true);
  previous_sub text := current_setting('request.jwt.claim.sub', true);
  participant_only boolean;
  result boolean := false;
begin
  if p_kind = 'course_assignment_published' then return false; end if;
  if (select edition from private.installation_identity) <> 'internal' then return false; end if;
  if not exists (select 1 from public.profiles where id = p_user and active) then
    return false;
  end if;
  participant_only := exists (
    select 1 from public.user_roles role
    where role.user_id = p_user and role.role = 'participant'
  ) and not exists (
    select 1 from public.user_roles role
    where role.user_id = p_user and role.role <> 'participant'
  );
  if participant_only and p_kind <> 'chat_message' and
     left(coalesce(p_kind, ''), 7) <> 'course_' then return false; end if;
  if private.invoice_owner_delivery_kind(p_kind) and not exists (
    select 1 from public.invoices invoice where invoice.id = p_resource and invoice.user_id = p_user
  ) then return false; end if;

  perform set_config('request.jwt.claim.sub', p_user::text, true);
  perform set_config('request.jwt.claims',
    jsonb_build_object('sub', p_user, 'role', 'authenticated', 'aal', 'aal1')::text, true);
  begin
    if p_kind in ('claim_confirmed', 'claim_cancelled', 'contract_available') then
      result := private.actor_active();
    elsif p_kind = 'substitution_closed' then
      result := private.actor_active() and exists (
        select 1 from private.job_substitutions substitution
        join public.job_claims claim on claim.id = substitution.original_claim_id
        where substitution.id = p_resource and
          p_user in (substitution.target_user_id, substitution.proposed_by, claim.lecturer_id)
      );
    else
      result := (private.notification_target(p_kind, p_resource)->>'href') is not null;
    end if;
  exception when insufficient_privilege then
    result := false;
  end;
  perform set_config('request.jwt.claim.sub', coalesce(previous_sub, ''), true);
  perform set_config('request.jwt.claims', coalesce(previous_claims, ''), true);
  return result;
exception when others then
  perform set_config('request.jwt.claim.sub', coalesce(previous_sub, ''), true);
  perform set_config('request.jwt.claims', coalesce(previous_claims, ''), true);
  raise;
end;
$$;

commit;
