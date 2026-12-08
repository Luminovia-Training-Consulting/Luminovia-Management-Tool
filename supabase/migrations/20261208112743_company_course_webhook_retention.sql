begin;

-- Keep the delivery history bounded even if the optional HTTPS worker is
-- stopped. The worker's existing lease-time pruning remains a fallback.
create function private.prune_company_course_webhook_deliveries()
returns integer language sql security invoker set search_path = '' as $$
  with due as (
    select id from private.company_course_webhook_deliveries
    where occurred_at < statement_timestamp() - interval '30 days'
    order by occurred_at limit 10000 for update skip locked
  ), removed as (
    delete from private.company_course_webhook_deliveries delivery using due
    where delivery.id = due.id returning delivery.id
  )
  select count(*)::integer from removed;
$$;

create function private.ensure_company_course_webhook_retention_schedule()
returns boolean language plpgsql security invoker set search_path = '' as $$
declare
  scheduled_job bigint;
  use_socket boolean := current_user = 'supabase_admin'
    and current_setting('cron.use_background_workers', true) = 'off';
begin
  if current_database() is distinct from current_setting('cron.database_name', true)
    or not ('pg_cron' = any(regexp_split_to_array(current_setting('shared_preload_libraries'), '\s*,\s*')))
    then return false; end if;
  if not exists (select 1 from pg_extension where extname = 'pg_cron') then
    if not exists (select 1 from pg_roles where rolname = current_user and rolsuper) then
      return false;
    end if;
    create extension pg_cron with schema pg_catalog;
  end if;
  if not has_schema_privilege(current_user, 'cron', 'USAGE') then return false; end if;
  if exists (
    select 1 from cron.job where jobname = 'portal-company-course-webhook-retention'
      and command = 'select private.prune_company_course_webhook_deliveries()' and active
      and (not use_socket or nodename = '')
  ) then return true; end if;
  scheduled_job := cron.schedule('portal-company-course-webhook-retention', '*/15 * * * *',
    'select private.prune_company_course_webhook_deliveries()');
  if use_socket then
    update cron.job set nodename = '' where jobid = scheduled_job;
  end if;
  return true;
end;
$$;

revoke all on function private.prune_company_course_webhook_deliveries(),
  private.ensure_company_course_webhook_retention_schedule() from public, anon, authenticated, service_role;
select private.ensure_company_course_webhook_retention_schedule();

create or replace function private.company_course_webhook_list(p_organisation uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.company_course_webhook_admin() then raise insufficient_privilege; end if;
  return coalesce((
    select jsonb_agg(
      (to_jsonb(summary) - 'accounting_events') ||
        case when summary.accounting_events then jsonb_build_object('accounting_events',true) else '{}'::jsonb end
      order by summary.active desc,summary.created_at desc,summary.id
    )
    from (
      select s.id,s.destination,s.created_at,s.premium_events,k.label as integration_label,
        s.accounting_issuer is not null as accounting_events,
        private.company_course_webhook_has_scope(k,s) as active,
        (select coalesce(jsonb_agg(to_jsonb(recent) order by recent.occurred_at desc,recent.id),'[]'::jsonb)
         from (select id,event_id,event_type,occurred_at,attempts,
           case when state = 'pending' and (not private.company_course_webhook_has_scope(k,s)
                or not private.company_course_webhook_delivery_current(k.organisation_id,d.premium_version,d.academy_release_commit)) then 'cancelled'
                when state = 'pending' and available_at <= statement_timestamp()
                    and (attempts >= 5 or occurred_at < statement_timestamp()-interval '1 day') then 'failed'
                else state end as state
           from private.company_course_webhook_deliveries d
           where d.subscription_id = s.id and d.occurred_at >= statement_timestamp() - interval '30 days'
           order by d.occurred_at desc,d.id desc limit 10) recent) as deliveries
      from private.company_course_webhooks s join private.company_integration_keys k on k.id = s.integration_id
      where k.organisation_id = p_organisation
        and (s.accounting_issuer is null or private.company_accounting_webhook_issuer(auth.uid()))
      order by active desc,s.created_at desc,s.id limit 100
    ) summary
  ),'[]'::jsonb);
end;
$$;

commit;
