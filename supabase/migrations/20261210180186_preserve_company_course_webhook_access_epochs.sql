begin;

-- Enqueued Premium deliveries carry the effective access epoch. The settings
-- revision can change when delegation changes without altering course access.
-- Keep the global LMS switch in the same live check as tenant access.
create or replace function private.company_course_webhook_premium_current(p_company uuid,p_version integer)
returns boolean language sql stable set search_path = '' as $$
  select p_version is null or (private.platform_lms_enabled() and exists (
    select 1 from private.company_premium_settings s
    where s.organisation_id = p_company and s.enabled and s.activation
      and coalesce(s.webhook_access_epoch,s.version) = p_version
  ))
$$;

commit;
