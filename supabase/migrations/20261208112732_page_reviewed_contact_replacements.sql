begin;

create index organisation_contacts_active_replacement_order
  on public.organisation_contacts (organisation_id, lower(name), id)
  where archived_at is null;

-- The preview identifies the assignments and tenant eligible for transfer.
-- Page through active same-company display names without returning contact
-- details. The writer still locks and compares the full reviewed assignments.
create function private.deletion_contact_choices(
  p_plan_id uuid, p_search text default '', p_after_id uuid default null
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  plan private.deletion_plans;
  source_organisation uuid;
  after_name text;
  search_text text := lower(trim(coalesce(p_search,'')));
begin
  if not private.actor_active() then raise insufficient_privilege; end if;
  if length(search_text) > 120 then raise invalid_parameter_value; end if;
  select * into plan from private.deletion_plans
    where id=p_plan_id and actor_id=auth.uid() and kind='organisation_contact'
      and expires_at > statement_timestamp();
  if not found then raise exception 'Preview unavailable' using errcode='22023'; end if;
  if not private.deletion_authorized(plan.kind,plan.target_id) then raise insufficient_privilege; end if;
  if (plan.snapshot#>>'{contact_reassignment,compatible}')::boolean is distinct from true
    or coalesce((plan.snapshot#>>'{contact_reassignment,course_count}')::bigint,0)
      + coalesce((plan.snapshot#>>'{contact_reassignment,company_default_count}')::bigint,0) = 0
    or exists (select from private.deletion_operations where plan_id=p_plan_id) then
    raise exception 'No eligible assignment transfer' using errcode='22023';
  end if;
  select organisation_id into source_organisation
    from public.organisation_contacts where id=plan.target_id;
  if not found then raise exception 'Preview changed' using errcode='40001'; end if;
  if p_after_id is not null then
    select lower(name) into after_name from public.organisation_contacts
      where id=p_after_id and organisation_id=source_organisation
        and archived_at is null and id<>plan.target_id
        and position(search_text in lower(name))>0;
    if not found then raise exception 'Contact page changed' using errcode='40001'; end if;
  end if;

  return (
    with candidates as materialized (
      select id,name,lower(name) as sort_name from public.organisation_contacts
      where organisation_id=source_organisation and archived_at is null
        and id<>plan.target_id and position(search_text in lower(name))>0
        and (p_after_id is null or (lower(name),id)>(after_name,p_after_id))
      order by lower(name),id limit 101
    ), page as (
      select * from candidates order by sort_name,id limit 100
    )
    select jsonb_build_object(
      'items', coalesce((select jsonb_agg(jsonb_build_object('id',id,'name',name)
        order by sort_name,id) from page),'[]'::jsonb),
      'next_cursor', case when (select count(*) from candidates)>100
        then (select id from page order by sort_name desc,id desc limit 1) end)
  );
end;
$$;

create function public.deletion_contact_choices(
  p_plan_id uuid, p_search text default '', p_after_id uuid default null
) returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.deletion_contact_choices(p_plan_id,p_search,p_after_id)
$$;

revoke all on function private.deletion_contact_choices(uuid,text,uuid),
  public.deletion_contact_choices(uuid,text,uuid)
  from public,anon,authenticated,service_role;
grant execute on function private.deletion_contact_choices(uuid,text,uuid),
  public.deletion_contact_choices(uuid,text,uuid) to authenticated;

notify pgrst, 'reload schema';
commit;
