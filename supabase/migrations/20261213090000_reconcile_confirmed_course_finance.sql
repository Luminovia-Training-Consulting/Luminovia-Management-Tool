begin;

-- A recorded company course price belongs to the job, not to each lecturer.
-- Anchor it to the first live accepted placement, independently of date filters.
create function private.internal_course_revenue_claim(p_job_id uuid) returns uuid
language sql stable set search_path = '' as $$
  select claim.id
  from public.job_claims claim
  cross join lateral (
    select slot.starts_at from public.assignment_sessions slot
    where slot.claim_id = claim.id and slot.released_at is null
    order by slot.starts_at limit 1
  ) first_slot
  where claim.job_id = p_job_id and claim.status = 'confirmed'
  order by first_slot.starts_at, claim.id
  limit 1;
$$;

revoke all on function private.internal_course_revenue_claim(uuid)
  from public, anon, authenticated, service_role;

create function pg_temp.replace_finance_source(definition text, anchor text, replacement text)
returns text language plpgsql set search_path = '' as $$
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected confirmed finance projection anchor: %', left(anchor, 100);
  end if;
  return replace(definition, anchor, replacement);
end;
$$;

do $migration$
declare d text;
begin
  d := pg_get_functiondef('private.finance_forecast(date,date,text,numeric)'::regprocedure);
  d := pg_temp.replace_finance_source(d,
    'DECLARE result jsonb; can_gross boolean; zone text; begins timestamptz; ends timestamptz;',
    'DECLARE result jsonb; can_gross boolean; zone text; begins timestamptz; ends timestamptz;
      confirmed_courses bigint; confirmed_assignments bigint;');
  d := pg_temp.replace_finance_source(d,
    '      coalesce(l.gross_total_amount,internal.amount) AS gross, job.company_internal',
    '      coalesce(l.gross_total_amount,internal.amount) AS gross, job.company_internal,
      winner.claim_id = c.id AS internal_price_anchor, job.id AS job_id, job.course_run_id');
  d := pg_temp.replace_finance_source(d,$old$    LEFT JOIN private.internal_course_revenue internal ON can_gross AND internal.job_id = job.id
      AND c.id = (SELECT assigned.id FROM public.job_claims assigned
        WHERE assigned.job_id = job.id AND assigned.status = 'confirmed' ORDER BY assigned.id LIMIT 1)$old$,$new$    LEFT JOIN LATERAL (
      SELECT private.internal_course_revenue_claim(job.id) AS claim_id
      WHERE can_gross AND job.company_internal
    ) winner ON true
    LEFT JOIN private.internal_course_revenue internal ON internal.job_id = job.id AND c.id = winner.claim_id$new$);
  d := pg_temp.replace_finance_source(d,
    'count(*) FILTER (WHERE company_internal AND gross IS NULL) AS unpriced_internal_count',
    'count(*) FILTER (WHERE internal_price_anchor AND gross IS NULL) AS unpriced_internal_count');
  d := pg_temp.replace_finance_source(d,
    '  INTO result FROM calendar CROSS JOIN currencies',
    '  , (SELECT count(DISTINCT (course_run_id IS NOT NULL, coalesce(course_run_id, job_id))) FROM accepted_rows)
    , (SELECT count(*) FROM accepted_rows)
  INTO result, confirmed_courses, confirmed_assignments FROM calendar CROSS JOIN currencies');
  execute pg_temp.replace_finance_source(d,
    '    ''payment_basis'', ''lecturer_invoice_payment_records'', ''months'', result',
    '    ''payment_basis'', ''lecturer_invoice_payment_records'', ''months'', result,
    ''confirmed_course_count'', confirmed_courses, ''confirmed_assignment_count'', confirmed_assignments');

  d := pg_get_functiondef('private.analytics_report(text,date,date,uuid)'::regprocedure);
  d := pg_temp.replace_finance_source(d,
    '    select c.id,c.currency,ledger.gross_total_amount,first_session.starts_at',
    '    select c.id,c.currency,coalesce(ledger.gross_total_amount, internal.amount) as gross_total_amount,
      first_session.starts_at, (winner.claim_id is not null and winner.claim_id <> c.id) as secondary_internal_placement');
  d := pg_temp.replace_finance_source(d,
    '    left join private.claim_revenue_ledger ledger on ledger.claim_id=c.id',
    '    left join private.claim_revenue_ledger ledger on ledger.claim_id=c.id
    left join lateral (
      select private.internal_course_revenue_claim(job.id) as claim_id
      where p_scope = ''staff'' and can_net and can_gross and job.company_internal
    ) winner on true
    left join private.internal_course_revenue internal on internal.job_id = job.id and winner.claim_id = c.id');
  d := pg_temp.replace_finance_source(d,
    '      case when can_gross then c.gross_total_amount end as gross',
    '      case when can_gross then c.gross_total_amount end as gross, c.secondary_internal_placement');
  d := pg_temp.replace_finance_source(d,
    '      count(*) filter(where gross is null) as missing_gross',
    '      sum(gross - net) as known_platform_margin,
      count(*) filter(where gross is null and not secondary_internal_placement) as missing_gross');
  execute pg_temp.replace_finance_source(d,
    '      ''missing_gross'',case when can_gross then coalesce(c.missing_gross,0) end,',
    '      ''missing_gross'',case when can_gross then coalesce(c.missing_gross,0) end,
      ''known_platform_margin'',case when p_scope = ''staff'' and can_net and can_gross
        then coalesce(c.known_platform_margin,0) end,');

  d := pg_get_functiondef('private.staff_lecturer_finance_report(uuid,date,date)'::regprocedure);
  d := pg_temp.replace_finance_source(d,
    '      sum(private.forecast_assignment_total(c.id)) as confirmed_fee,',
    '      sum(agreed.fee) as confirmed_fee,');
  d := pg_temp.replace_finance_source(d,
    '      sum(coalesce(gross.platform_total_amount,internal.amount)) as platform,',
    '      sum(coalesce(gross.gross_total_amount,internal.amount) - agreed.fee) as platform,');
  d := pg_temp.replace_finance_source(d,
    '      count(*) filter (where gross.claim_id is null and internal.job_id is null) as missing_gross',
    '      count(*) filter (where gross.claim_id is null and internal.job_id is null
        and (not job.company_internal or winner.claim_id = c.id)) as missing_gross');
  execute pg_temp.replace_finance_source(d,$old$    left join private.internal_course_revenue internal on can_gross and internal.job_id = c.job_id
      and c.id = (select assigned.id from public.job_claims assigned where assigned.job_id = c.job_id
        and assigned.status = 'confirmed' order by assigned.id limit 1)$old$,$new$    join public.jobs job on job.id = c.job_id
    left join lateral (
      select private.internal_course_revenue_claim(c.job_id) as claim_id
      where can_gross and job.company_internal
      offset 0
    ) winner on true
    left join private.internal_course_revenue internal on internal.job_id = c.job_id
      and winner.claim_id = c.id
    cross join lateral (
      select private.forecast_assignment_total(c.id) as fee offset 0
    ) agreed$new$);

  d := pg_get_functiondef('private.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)'::regprocedure);
  execute pg_temp.replace_finance_source(d,$old$    left join private.internal_course_revenue internal on can_gross and internal.job_id = j.id
      and n.claim_id = (select assigned.id from public.job_claims assigned where assigned.job_id = j.id
        and assigned.status = 'confirmed' order by assigned.id limit 1)$old$,$new$    left join private.internal_course_revenue internal on can_gross and internal.job_id = j.id
      and n.claim_id = private.internal_course_revenue_claim(j.id)$new$);
end
$migration$;

notify pgrst, 'reload schema';
commit;
