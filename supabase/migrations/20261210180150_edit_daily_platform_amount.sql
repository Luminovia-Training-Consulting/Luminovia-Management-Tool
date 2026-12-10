begin;

-- Expose the explicit fixed-day choice without granting the multi-mode price
-- worker. The worker locks the offer, checks current authority and existing
-- claims, validates exact gross amounts, and records the existing audit event.
create function private.set_job_commission_daily(p_job_id uuid,p_gross_amount numeric,
  p_gross_total_amount numeric,p_platform_share_per_teaching_day numeric)
returns void language plpgsql security definer set search_path = '' as $$
begin
  if p_platform_share_per_teaching_day is null then raise invalid_parameter_value; end if;
  perform private.set_job_commission_priced(p_job_id,p_gross_amount,p_gross_total_amount,
    null,p_platform_share_per_teaching_day);
end;
$$;

create function public.set_job_commission_daily(p_job_id uuid,p_gross_amount numeric,
  p_gross_total_amount numeric,p_platform_share_per_teaching_day numeric)
returns void language sql security invoker set search_path = '' as $$
  select private.set_job_commission_daily(p_job_id,p_gross_amount,p_gross_total_amount,p_platform_share_per_teaching_day);
$$;

revoke all on function private.set_job_commission_daily(uuid,numeric,numeric,numeric),
  public.set_job_commission_daily(uuid,numeric,numeric,numeric) from public, anon, authenticated, service_role;
grant execute on function private.set_job_commission_daily(uuid,numeric,numeric,numeric),
  public.set_job_commission_daily(uuid,numeric,numeric,numeric) to authenticated;

notify pgrst, 'reload schema';
commit;
