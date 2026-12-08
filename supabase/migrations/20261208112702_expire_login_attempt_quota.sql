-- Remove aged login-identifier hashes off the login path. Keep the existing
-- ten-minute quota and service-only reservation exactly as deployed.
begin;

create index login_attempt_budget_expiry
  on private.login_attempt_budget (window_start, identifier_hash);

create function private.prune_login_attempt_budget() returns integer
language sql security invoker set search_path = '' as $$
  with expired as (
    select identifier_hash from private.login_attempt_budget
    where window_start < statement_timestamp() - interval '1 hour'
    order by window_start, identifier_hash
    limit 5000 for update skip locked
  ), removed as (
    delete from private.login_attempt_budget b using expired
    where b.identifier_hash = expired.identifier_hash
    returning b.identifier_hash
  )
  select count(*)::integer from removed;
$$;

-- Native managed deployments can arm this with their existing pg_cron,
-- while owned bootstraps re-arm as supabase_admin over the local socket.
create function private.ensure_login_attempt_retention_schedule() returns boolean
language plpgsql security invoker set search_path = '' as $$
declare
  scheduled_job bigint;
  use_socket boolean := current_user = 'supabase_admin'
    and current_setting('cron.use_background_workers', true) = 'off';
begin
  if current_database() is distinct from current_setting('cron.database_name', true)
    or not exists (select 1 from pg_catalog.pg_extension where extname = 'pg_cron')
    or not pg_catalog.has_schema_privilege(current_user, 'cron', 'USAGE') then
    return false;
  end if;
  select jobid into scheduled_job from cron.job
    where jobname = 'portal-login-attempt-retention'
      and command = 'select private.prune_login_attempt_budget()'
      and database = current_database() and active
    order by (username = current_user) desc, jobid limit 1;
  if scheduled_job is null then
    scheduled_job := cron.schedule('portal-login-attempt-retention', '*/5 * * * *',
      'select private.prune_login_attempt_budget()');
  end if;
  if use_socket then
    update cron.job set nodename = '' where jobid = scheduled_job and nodename <> '';
  end if;
  return true;
end;
$$;

revoke all on function private.prune_login_attempt_budget(),
  private.ensure_login_attempt_retention_schedule()
from public, anon, authenticated, service_role;

select private.ensure_login_attempt_retention_schedule();

commit;
