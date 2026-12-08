begin;

-- The settings revision also detects concurrent edits to delegation. Only
-- changes to effective access should fence an existing Premium delivery.
-- Use the old revision until each row changes naturally. This preserves current
-- leases without rewriting settings or producing synthetic audit entries.
alter table private.company_premium_settings
  add column webhook_access_epoch integer;

create function private.advance_company_webhook_access_epoch()
returns trigger language plpgsql security invoker set search_path = '' as $$
begin
  new.webhook_access_epoch := coalesce(old.webhook_access_epoch, old.version);
  if (old.enabled and old.activation) is distinct from (new.enabled and new.activation) then
    new.webhook_access_epoch := new.webhook_access_epoch + 1;
  end if;
  return new;
end;
$$;

create trigger advance_company_webhook_access_epoch
  before update of enabled, activation, version on private.company_premium_settings for each row
  when (old.version is distinct from new.version
    or (old.enabled and old.activation) is distinct from (new.enabled and new.activation))
  execute function private.advance_company_webhook_access_epoch();

create or replace function private.company_course_webhook_premium_current(p_company uuid, p_version integer)
returns boolean language sql stable set search_path = '' as $$
  select p_version is null or exists (
    select 1 from private.company_premium_settings settings
    where settings.organisation_id = p_company and settings.enabled and settings.activation
      and coalesce(settings.webhook_access_epoch, settings.version) = p_version
  )
$$;

create function private.academy_webhook_event_available(p_event text)
returns boolean language sql stable set search_path = '' as $$
  select p_event not in ('course.exam_published', 'course.completion_changed')
    or not private.academy_standard_lms_licence()
$$;

create or replace function private.enqueue_company_course_webhook(
  p_course uuid, p_organisation uuid, p_event text, p_premium boolean default false
)
returns void language plpgsql security definer set search_path = '' as $$
declare
  event_id uuid := gen_random_uuid();
  entitlement_version integer;
  active_release text;
begin
  if (select edition from private.installation_identity) <> 'internal' then
    if private.academy_course_access_status() is distinct from 'active'
      or not private.academy_webhook_event_available(p_event) then return; end if;
    select release_commit into strict active_release from private.academy_course_access;
  elsif p_premium then
    select coalesce(webhook_access_epoch, version) into entitlement_version from private.company_premium_settings
    where organisation_id = p_organisation and enabled and activation;
    if not found then return; end if;
  end if;
  insert into private.company_course_webhook_deliveries(
    event_id, subscription_id, course_id, event_type, premium_version, academy_release_commit
  )
    select event_id, s.id, p_course, p_event, entitlement_version, active_release
    from private.company_course_webhooks s join private.company_integration_keys k on k.id = s.integration_id
    where k.organisation_id = p_organisation and s.accounting_issuer is null
      and private.company_course_webhook_has_scope(k,s) and (not p_premium or s.premium_events)
    on conflict(subscription_id, course_id, event_type, source_transaction) do nothing;
end;
$$;

create or replace function private.company_webhook_resource_current(
  p_company uuid, p_accounting_issuer uuid, d private.company_course_webhook_deliveries
)
returns boolean language sql stable set search_path = '' as $$
  select case when d.invoice_id is not null then p_accounting_issuer is not null
    and exists (select 1 from private.accounting_customer_invoices i
      where i.id = d.invoice_id and i.organisation_id = p_company)
  else p_accounting_issuer is null
    and exists (select 1 from public.course_runs r where r.id = d.course_id
      and r.organisation_id = p_company and r.published and r.archived_at is null)
    and private.company_course_webhook_delivery_current(p_company,d.premium_version,d.academy_release_commit)
    and (d.academy_release_commit is null or private.academy_webhook_event_available(d.event_type))
  end;
$$;

-- A signed renewal can change the package without changing the release.
-- Cancel these leases in the renewal transaction so an upgrade cannot revive them.
create function private.cancel_downgraded_academy_webhooks()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  update private.company_course_webhook_deliveries
  set state = 'cancelled', lease_token = null
  where state = 'pending' and academy_release_commit = old.terms->>'release_commit'
    and event_type in ('course.exam_published', 'course.completion_changed');
  return null;
end;
$$;

create trigger cancel_downgraded_academy_webhooks
  after update of terms on private.installation_verified_licence for each row
  when (old.terms->'modules' = '["lms"]'::jsonb and new.terms->'modules' = '["lms-standard"]'::jsonb)
  execute function private.cancel_downgraded_academy_webhooks();

-- Installations already running Standard may retain deliveries from a
-- package change that predated this migration.
update private.company_course_webhook_deliveries
set state = 'cancelled', lease_token = null
where state = 'pending' and academy_release_commit is not null
  and event_type in ('course.exam_published', 'course.completion_changed')
  and private.academy_standard_lms_licence();

revoke all on function private.advance_company_webhook_access_epoch(),
  private.academy_webhook_event_available(text), private.cancel_downgraded_academy_webhooks()
  from public, anon, authenticated, service_role;

commit;
