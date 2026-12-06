begin;

-- Keep planning amounts out of the participant and lecturer template projection.
-- These defaults are never used as accepted contractual or financial snapshots.
create table private.course_template_planning_budgets (
  template_id uuid primary key references public.course_templates(id) on delete cascade,
  amount numeric(12,2) not null check (amount between 0.01 and 9999999999.99),
  currency text not null check (currency in ('EUR', 'AUD', 'USD', 'CHF'))
);
alter table private.course_template_planning_budgets enable row level security;
revoke all on private.course_template_planning_budgets from public, anon, authenticated, service_role;

-- Called after the existing template save has checked authority and locked or
-- inserted the template. An omitted budget preserves an existing value.
create function private.write_course_template_planning_budget(p_template_id uuid, p_budget jsonb)
returns void language plpgsql security invoker set search_path = '' as $$
declare
  budget_amount numeric;
  budget_currency text;
begin
  if p_budget = 'null'::jsonb then
    delete from private.course_template_planning_budgets where template_id = p_template_id;
    return;
  end if;
  if jsonb_typeof(p_budget) is distinct from 'object'
    or (p_budget - array['amount', 'currency']) <> '{}'::jsonb
    or jsonb_typeof(p_budget->'amount') is distinct from 'number'
    or jsonb_typeof(p_budget->'currency') is distinct from 'string' then
    raise exception 'Invalid planning budget' using errcode = '22023';
  end if;
  budget_amount := (p_budget->>'amount')::numeric;
  budget_currency := p_budget->>'currency';
  if budget_amount not between 0.01 and 9999999999.99
    or budget_amount <> round(budget_amount, 2)
    or budget_currency not in ('EUR', 'AUD', 'USD', 'CHF') then
    raise exception 'Invalid planning budget' using errcode = '22023';
  end if;
  insert into private.course_template_planning_budgets (template_id, amount, currency)
    values (p_template_id, budget_amount, budget_currency)
  on conflict (template_id) do update set amount = excluded.amount, currency = excluded.currency;
end;
$$;
revoke all on function private.write_course_template_planning_budget(uuid, jsonb) from public, anon, authenticated, service_role;

-- Extend the current writer without copying or weakening its established
-- company ownership, active membership and published-course locking rules.
do $migration$
declare
  definition text := pg_get_functiondef('private.save_course_template(uuid,jsonb)'::regprocedure);
  company_fields constant text := $old$'archived','owner_organisation_id','exam_required'])$old$;
  final_return constant text := 'return target;';
begin
  if cardinality(string_to_array(definition, company_fields)) <> 2
    or cardinality(string_to_array(definition, final_return)) <> 2 then
    raise exception 'Expected the existing template writer';
  end if;
  definition := replace(definition, company_fields, $new$'archived','owner_organisation_id','exam_required','planning_budget'])$new$);
  execute replace(definition, final_return, $new$
    if p_payload ? 'planning_budget' then
      perform private.write_course_template_planning_budget(target, p_payload->'planning_budget');
    end if;
    return target;$new$);
end;
$migration$;

-- A budget is owned by its template. Include it in reviewed template deletion
-- scopes before the existing foreign-key blocker check.
do $migration$
declare
  definition text := pg_get_functiondef('private.deletion_scope_before_chat_hiding(text,uuid)'::regprocedure);
  relation_marker constant text := $old$'public.course_template_topics->public.course_templates'$old$;
begin
  if cardinality(string_to_array(definition, relation_marker)) <> 2 then
    raise exception 'Expected the existing template deletion ownership';
  end if;
  execute replace(definition, relation_marker, relation_marker ||
    $new$,'private.course_template_planning_budgets->public.course_templates'$new$);
end;
$migration$;
create trigger permanent_deletion_fence
before insert or update or delete on private.course_template_planning_budgets
for each row execute function private.guard_permanent_deletion();

-- Return only the selected template's planning default, after checking the
-- current account and current template ownership. Other readers receive null.
create function private.course_template_planning_budget(p_template_id uuid)
returns jsonb language sql stable security definer set search_path = '' as $$
  select jsonb_build_object('amount', budget.amount, 'currency', budget.currency)
  from private.course_template_planning_budgets budget
  join public.course_templates template on template.id = budget.template_id
  where template.id = p_template_id
    and (select private.actor_active())
    and (private.has_permission('courses.manage') or private.client_has_organisation(template.owner_organisation_id));
$$;
create function public.course_template_planning_budget(p_template_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_template_planning_budget(p_template_id);
$$;
revoke all on function private.course_template_planning_budget(uuid), public.course_template_planning_budget(uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.course_template_planning_budget(uuid), public.course_template_planning_budget(uuid)
  to authenticated;

notify pgrst, 'reload schema';
commit;
