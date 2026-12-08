begin;

-- Preserve the existing forecast contract for explicit scenarios and receipts.
-- Its confirmed-only projection avoids reading the pipeline or payment rows.
do $$
declare definition text := pg_get_functiondef('private.finance_forecast(date,date,numeric)'::regprocedure);
declare expected text;
begin
  foreach expected in array array[
    'p_pipeline_probability numeric DEFAULT 0)',
    '  PERFORM private.finance_forecast_period(p_from, p_until);',
    '    WHERE j.status = ''published''',
    '    WHERE can_gross AND r.job_id IS NULL',
    '    WHERE p.voided_at IS NULL AND p.paid_at'
  ] loop
    if strpos(definition, expected) = 0 then raise exception 'Unexpected finance forecast projection'; end if;
  end loop;
  definition := replace(definition, 'p_pipeline_probability numeric DEFAULT 0)',
    'p_projection text, p_pipeline_probability numeric DEFAULT 0)');
  definition := replace(definition, '  PERFORM private.finance_forecast_period(p_from, p_until);', $validation$
  IF p_projection IS NULL OR p_projection NOT IN ('full', 'confirmed') THEN
    RAISE EXCEPTION 'Invalid forecast projection' USING errcode = '22023';
  END IF;
  PERFORM private.finance_forecast_period(p_from, p_until);$validation$);
  definition := replace(definition, '    WHERE j.status = ''published''', '    WHERE p_projection = ''full'' AND j.status = ''published''');
  definition := replace(definition, '    WHERE can_gross AND r.job_id IS NULL', '    WHERE p_projection = ''full'' AND can_gross AND r.job_id IS NULL');
  execute replace(definition, '    WHERE p.voided_at IS NULL AND p.paid_at', '    WHERE p_projection = ''full'' AND p.voided_at IS NULL AND p.paid_at');
end;
$$;

create or replace function private.finance_forecast(p_from date, p_until date, p_pipeline_probability numeric default 0)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.finance_forecast(p_from, p_until, 'full', p_pipeline_probability);
$$;

create function public.finance_forecast(p_from date, p_until date, p_projection text, p_pipeline_probability numeric default 0)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.finance_forecast(p_from, p_until, p_projection, p_pipeline_probability);
$$;

revoke all on function private.finance_forecast(date,date,text,numeric), public.finance_forecast(date,date,text,numeric)
  from public, anon, authenticated, service_role;
grant execute on function private.finance_forecast(date,date,text,numeric), public.finance_forecast(date,date,text,numeric)
  to authenticated;

commit;
