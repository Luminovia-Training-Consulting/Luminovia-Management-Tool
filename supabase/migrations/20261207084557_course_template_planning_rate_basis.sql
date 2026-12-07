begin;

-- Keep planning rates private and interpret old budget rows as fixed totals.
-- This is planning data, so accepted offers and claim snapshots are untouched.
alter table private.course_template_planning_budgets
  add column rate_unit text not null default 'fixed_total'
  check (rate_unit in ('fixed_total', 'per_day', 'per_hour', 'per_teaching_unit'));

-- The enclosing template writer retains its lock and company/manager checks.
-- Only the original-currency budget and its basis belong in company-editable data.
create or replace function private.write_course_template_planning_budget(p_template_id uuid, p_budget jsonb)
returns void language plpgsql security invoker set search_path = '' as $$
declare
  budget_amount numeric;
  budget_currency text;
  budget_unit text;
begin
  if p_budget = 'null'::jsonb then
    delete from private.course_template_planning_budgets where template_id = p_template_id;
    return;
  end if;
  if jsonb_typeof(p_budget) is distinct from 'object'
    or (p_budget - array['amount', 'currency', 'rate_unit']) <> '{}'::jsonb
    or jsonb_typeof(p_budget->'amount') is distinct from 'number'
    or jsonb_typeof(p_budget->'currency') is distinct from 'string'
    or (p_budget ? 'rate_unit' and jsonb_typeof(p_budget->'rate_unit') is distinct from 'string') then
    raise exception 'Invalid planning budget' using errcode = '22023';
  end if;
  budget_amount := (p_budget->>'amount')::numeric;
  budget_currency := p_budget->>'currency';
  budget_unit := coalesce(p_budget->>'rate_unit', 'fixed_total');
  if budget_amount not between 0.01 and 9999999999.99
    or budget_amount <> round(budget_amount, 2)
    or budget_currency not in ('EUR', 'AUD', 'USD', 'CHF')
    or budget_unit not in ('fixed_total', 'per_day', 'per_hour', 'per_teaching_unit') then
    raise exception 'Invalid planning budget' using errcode = '22023';
  end if;
  insert into private.course_template_planning_budgets (template_id, amount, currency, rate_unit)
    values (p_template_id, budget_amount, budget_currency, budget_unit)
  on conflict (template_id) do update set
    amount = excluded.amount, currency = excluded.currency, rate_unit = excluded.rate_unit;
end;
$$;

-- Preserve the existing fixed-price representation and omit all split data.
create or replace function private.course_template_planning_budget(p_template_id uuid)
returns jsonb language sql stable security definer set search_path = '' as $$
  select jsonb_build_object('amount', budget.amount, 'currency', budget.currency)
    || case when budget.rate_unit = 'fixed_total' then '{}'::jsonb
      else jsonb_build_object('rate_unit', budget.rate_unit) end
  from private.course_template_planning_budgets budget
  join public.course_templates template on template.id = budget.template_id
  where template.id = p_template_id
    and (select private.actor_active())
    and (private.has_permission('courses.manage') or private.client_has_organisation(template.owner_organisation_id));
$$;

commit;
