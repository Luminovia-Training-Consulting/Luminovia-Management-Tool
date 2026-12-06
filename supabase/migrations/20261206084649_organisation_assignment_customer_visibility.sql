begin;

-- Keep one optional override per company with a monotonic revision, including
-- when returning to the installation default.
create table private.organisation_assignment_customer_policies (
  organisation_id uuid primary key references public.organisations(id) on delete cascade,
  mode text not null check (mode in ('inherit','scheduled','on_confirmation','management_only')),
  lead_hours integer not null check (lead_hours between 0 and 8760),
  revision integer not null check (revision > 0)
);
alter table private.organisation_assignment_customer_policies enable row level security;
revoke all on private.organisation_assignment_customer_policies from public, anon, authenticated, service_role;

create function private.organisation_assignment_customer_settings(p_organisation_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  if not (private.has_permission('jobs.manage') and private.has_permission('organisations.manage'))
    or not exists (select 1 from public.organisations where id = p_organisation_id and archived_at is null)
  then raise insufficient_privilege; end if;
  return (
    select jsonb_build_object('mode',coalesce(policy.mode,'inherit'),
      'lead_hours',coalesce(policy.lead_hours,defaults.lead_hours),'revision',coalesce(policy.revision,0))
    from private.assignment_customer_policy defaults
    left join private.organisation_assignment_customer_policies policy on policy.organisation_id = p_organisation_id
  );
end
$$;

create function private.save_organisation_assignment_customer_settings(
  p_organisation_id uuid, p_mode text, p_lead_hours integer, p_expected_revision integer
) returns jsonb language plpgsql security definer set search_path = '' as $$
declare current_revision integer;
begin
  if p_mode is null or p_mode not in ('inherit','scheduled','on_confirmation','management_only')
    or p_lead_hours is null or p_lead_hours not between 0 and 8760
    or p_expected_revision is null or p_expected_revision < 0 then raise invalid_parameter_value; end if;
  perform 1 from public.profiles where id=auth.uid() and active for share;
  if not found or not (private.has_permission('jobs.manage') and private.has_permission('organisations.manage'))
    then raise insufficient_privilege; end if;
  perform 1 from public.organisations where id=p_organisation_id and archived_at is null for no key update;
  if not found then raise insufficient_privilege; end if;
  current_revision := (private.organisation_assignment_customer_settings(p_organisation_id)->>'revision')::integer;
  if current_revision <> p_expected_revision then raise serialization_failure; end if;
  insert into private.organisation_assignment_customer_policies(organisation_id,mode,lead_hours,revision)
  values (p_organisation_id,p_mode,p_lead_hours,current_revision+1)
  on conflict (organisation_id) do update
    set mode=excluded.mode,lead_hours=excluded.lead_hours,revision=excluded.revision;
  insert into public.audit_events(actor_id,action,resource_id,details)
  values (auth.uid(),'assignment.customer_visibility_changed',p_organisation_id,
    jsonb_build_object('mode',p_mode,'lead_hours',p_lead_hours));
  return private.organisation_assignment_customer_settings(p_organisation_id);
end
$$;

create function public.organisation_assignment_customer_settings(p_organisation_id uuid) returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.organisation_assignment_customer_settings(p_organisation_id)
$$;
create function public.save_organisation_assignment_customer_settings(
  p_organisation_id uuid, p_mode text, p_lead_hours integer, p_expected_revision integer
) returns jsonb language sql security invoker set search_path = '' as $$
  select private.save_organisation_assignment_customer_settings(p_organisation_id,p_mode,p_lead_hours,p_expected_revision)
$$;

-- Resolve the same unambiguous owner used by other customer order decisions.
-- The effective policy is used on the permission boundary, not just in the UI.
create function private.effective_assignment_customer_policy(p_job_id uuid)
returns table(mode text, lead_hours integer) language sql stable set search_path = '' as $$
  select coalesce(policy.mode,defaults.mode),coalesce(policy.lead_hours,defaults.lead_hours)
  from private.assignment_customer_policy defaults
  left join private.organisation_assignment_customer_policies policy
    on policy.organisation_id=private.customer_order_job_organisation(p_job_id) and policy.mode<>'inherit'
$$;

do $migration$
declare
  target regprocedure;
  definition text;
  source constant text := 'cross join private.assignment_customer_policy policy';
begin
  foreach target in array array['private.can_read_assignment_customer(uuid)'::regprocedure,
    'private.assignment_customer_reveal_at(uuid)'::regprocedure]
  loop
    definition := pg_get_functiondef(target);
    if cardinality(string_to_array(definition,source)) <> 2 then
      raise exception 'Expected the customer visibility policy in %',target;
    end if;
    execute replace(definition,source,'cross join private.effective_assignment_customer_policy(p_job_id) policy');
  end loop;
end
$migration$;

revoke all on function private.effective_assignment_customer_policy(uuid),
  private.organisation_assignment_customer_settings(uuid), public.organisation_assignment_customer_settings(uuid),
  private.save_organisation_assignment_customer_settings(uuid,text,integer,integer),
  public.save_organisation_assignment_customer_settings(uuid,text,integer,integer)
from public, anon, authenticated, service_role;

grant execute on function private.organisation_assignment_customer_settings(uuid),
  public.organisation_assignment_customer_settings(uuid),
  private.save_organisation_assignment_customer_settings(uuid,text,integer,integer),
  public.save_organisation_assignment_customer_settings(uuid,text,integer,integer)
to authenticated;

commit;
