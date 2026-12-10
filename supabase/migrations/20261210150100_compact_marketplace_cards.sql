begin;

-- The card needs an excerpt and a schedule summary. Share the offer, customer
-- and quote checks with the exact detail before adding either projection.
create function private.job_discovery_projected_item(p_job_id uuid, p_card boolean)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select jsonb_build_object(
    'id', job.id, 'title', job.title,
    'description', case when p_card and length(job.description) > 480
      then left(job.description, 480) || '…' else job.description end,
    'customer_name', case when visibility.customer then job.customer_name else '' end,
    'customer_hidden', not visibility.customer,
    'delivery_type', job.delivery_type, 'delivery_summary', private.training_offer_delivery(job.id),
    'location', case when visibility.customer then job.location else '' end,
    'time_zone', job.time_zone, 'status', job.status, 'company_internal', job.company_internal,
    'total_amount', quote.total_amount, 'currency', job.currency, 'urgent_reopened_at', job.urgent_reopened_at
  ) || case when p_card then (
    select jsonb_build_object('first_starts_at', min(session.starts_at), 'session_count', count(*))
    from public.job_sessions session where session.job_id = job.id
  ) else jsonb_build_object(
    'customer_reveal_at', case when not visibility.customer then private.assignment_customer_reveal_at(job.id) end,
    'amount', quote.amount, 'rate_unit', job.rate_unit, 'terms', job.terms, 'terms_version', quote.terms_version,
    'requires_contract', job.requires_contract, 'claim_deadline', job.claim_deadline,
    'capacity', job.capacity, 'capacity_basis', job.capacity_basis, 'created_at', job.created_at,
    'job_sessions', coalesce((
      select jsonb_agg(jsonb_build_object('id', session.id, 'job_id', session.job_id,
        'starts_at', session.starts_at, 'ends_at', session.ends_at) order by session.starts_at, session.id)
      from public.job_sessions session where session.job_id = job.id
    ), '[]'::jsonb),
    'job_requirements', coalesce((
      select jsonb_agg(jsonb_build_object('topic_id', requirement.topic_id) order by requirement.topic_id)
      from public.job_requirements requirement where requirement.job_id = job.id
    ), '[]'::jsonb),
    'confirmed_count', staffing.confirmed_count,
    'open_positions', case when job.status = 'published'
      then greatest(0, job.capacity - staffing.confirmed_count) else 0 end
  ) end
  from public.jobs job
  cross join lateral (select private.can_read_assignment_customer(job.id) as customer offset 0) visibility
  left join lateral private.job_discovery_quote(job.id) quote on true
  left join lateral (
    select count(*) as confirmed_count
    from public.job_claims claim where p_card is not true and claim.job_id = job.id and claim.status = 'confirmed'
  ) staffing on true
  where job.id = p_job_id and private.can_read_job(job.id)
$$;

create or replace function private.job_discovery_item(p_job_id uuid)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.job_discovery_projected_item(p_job_id, false)
$$;

-- Both callers share the installed paging logic, including visibility,
-- calendar filters, priority order and the actor's current quote fingerprint.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.job_discovery(jsonb,jsonb,integer)'::regprocedure);
  signature constant text := $old$private.job_discovery(p_filters jsonb DEFAULT '{}'::jsonb, p_cursor jsonb DEFAULT NULL::jsonb, p_limit integer DEFAULT 50)$old$;
  projection constant text := 'private.job_discovery_item(job_id)';
begin
  if cardinality(string_to_array(definition, signature)) <> 2
    or cardinality(string_to_array(definition, projection)) <> 2 then
    raise exception 'Expected the installed marketplace page signature and result projection';
  end if;
  definition := replace(definition, signature,
    'private.job_discovery_page(p_filters jsonb, p_cursor jsonb, p_limit integer, p_card boolean)');
  execute replace(definition, projection, 'private.job_discovery_projected_item(job_id, p_card)');
end;
$migration$;

create or replace function private.job_discovery(
  p_filters jsonb default '{}'::jsonb, p_cursor jsonb default null, p_limit integer default 50
) returns jsonb language sql stable security definer set search_path = '' as $$
  select private.job_discovery_page(p_filters, p_cursor, p_limit, false)
$$;

-- The extra required argument makes PostgREST select this overload only on
-- explicit opt-in. Existing clients and the exact job detail stay compatible.
create function public.job_discovery(
  p_projection text, p_filters jsonb default '{}'::jsonb, p_cursor jsonb default null,
  p_limit integer default 50
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if p_projection is distinct from 'card' then raise invalid_parameter_value; end if;
  return private.job_discovery_page(p_filters, p_cursor, p_limit, true);
end;
$$;

revoke all on function private.job_discovery_projected_item(uuid, boolean),
  private.job_discovery_page(jsonb, jsonb, integer, boolean),
  public.job_discovery(text, jsonb, jsonb, integer) from public, anon, authenticated, service_role;
grant execute on function private.job_discovery_page(jsonb, jsonb, integer, boolean),
  public.job_discovery(text, jsonb, jsonb, integer) to authenticated;

notify pgrst, 'reload schema';
commit;
