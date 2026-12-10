begin;

-- Keep the existing earnings authority, amount decisions and ordering. The
-- export is one JSON value rather than a table response, so the Data API's
-- ordinary row cap does not silently truncate the requested CSV. Only its
-- seven source fields leave the database.
create function public.finance_earnings_export(p_all boolean default false)
returns jsonb
language sql stable security invoker set search_path = '' as $$
  select coalesce(jsonb_agg(jsonb_build_object(
    'title', earning.title,
    'lecturer_name', earning.lecturer_name,
    'customer_name', earning.customer_name,
    'starts_at', earning.starts_at,
    'total_amount', earning.total_amount::text,
    'currency', earning.currency,
    'stage', earning.stage
  ) order by earning.ordinality), '[]'::jsonb)
  from private.finance_earnings(coalesce(p_all,false)) with ordinality earning;
$$;

revoke all on function public.finance_earnings_export(boolean)
  from public, anon, authenticated, service_role;
grant execute on function public.finance_earnings_export(boolean) to authenticated;

notify pgrst, 'reload schema';
commit;
