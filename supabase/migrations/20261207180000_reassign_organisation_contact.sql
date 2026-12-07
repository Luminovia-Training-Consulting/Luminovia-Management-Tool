begin;

-- Keep the referenced run identities and versions in the server-side review.
-- A different set of references with the same count requires another preview.
alter function private.deletion_snapshot(text,uuid) rename to deletion_snapshot_before_contact_reassignment;
create function private.deletion_snapshot(p_kind text, p_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  snapshot jsonb := private.deletion_snapshot_before_contact_reassignment(p_kind,p_id);
  course_count bigint;
  dispatch_count bigint;
  course_hash text;
  dispatch_hash text;
  compatible boolean;
begin
  if p_kind = 'organisation_contact' then
    select count(*), md5(coalesce(string_agg(
      jsonb_build_array(s.run_id,s.version,r.organisation_id)::text, ',' order by s.run_id
    ),'')), coalesce(bool_and(r.organisation_id is not distinct from c.organisation_id),true)
    into course_count,course_hash,compatible
    from private.course_workspace_settings s
    join public.course_runs r on r.id = s.run_id
    join public.organisation_contacts c on c.id = s.contact_id
    where s.contact_id = p_id;

    select count(*), md5(coalesce(string_agg(s.organisation_id::text, ',' order by s.organisation_id),''))
    into dispatch_count,dispatch_hash from private.company_dispatch_settings s where s.contact_id = p_id;
    compatible := compatible and not exists (
      select 1 from private.company_dispatch_settings s join public.organisation_contacts c on c.id = s.contact_id
      where c.id = p_id and s.organisation_id <> c.organisation_id
    );
    snapshot := snapshot || jsonb_build_object('contact_reassignment',jsonb_build_object(
      'course_count',course_count,'course_hash',course_hash,'company_default_count',dispatch_count,
      'dispatch_hash',dispatch_hash,'compatible',compatible));
  end if;
  return snapshot;
end;
$$;
revoke all on function private.deletion_snapshot_before_contact_reassignment(text,uuid),private.deletion_snapshot(text,uuid) from public,anon,authenticated,service_role;

-- The caller has already passed the ordinary deletion preview checks. Only list
-- names of active contacts from the same company when an assignment can move.
create function private.contact_reassignment_preview(p_id uuid,p_review jsonb)
returns jsonb language sql stable set search_path = '' as $$
  with candidates as (
    select c.id,c.name from public.organisation_contacts c
    join public.organisation_contacts target on target.id = p_id and target.organisation_id = c.organisation_id
    where c.archived_at is null and c.id <> p_id
    order by lower(c.name),c.id limit 101
  )
  select case when (p_review->>'compatible')::boolean and
    (p_review->>'course_count')::bigint + (p_review->>'company_default_count')::bigint > 0 then
    jsonb_build_object('contact_reassignment', jsonb_build_object(
      'course_count',p_review->'course_count','company_default_count',p_review->'company_default_count',
      'replacements',(select coalesce(jsonb_agg(jsonb_build_object('id',id,'name',name) order by lower(name),id),'[]'::jsonb)
        from (select id,name from candidates order by lower(name),id limit 100) choices),
      'has_more',(select count(*) > 100 from candidates)))
    else '{}'::jsonb end
$$;
revoke all on function private.contact_reassignment_preview(uuid,jsonb) from public,anon,authenticated,service_role;

do $migration$
declare
  definition text := pg_get_functiondef('private.deletion_preview(text,uuid)'::regprocedure);
  anchor constant text := $old$'expires_at',plan.expires_at);$old$;
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Unexpected deletion preview contract';
  end if;
  execute replace(definition,anchor,
    $new$'expires_at',plan.expires_at) || case when p_kind='organisation_contact' then private.contact_reassignment_preview(p_id,snapshot->'contact_reassignment') else '{}'::jsonb end;$new$);
end;
$migration$;

create function private.reassign_organisation_contact(p_plan_id uuid,p_replacement_id uuid)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  plan private.deletion_plans;
  source_contact public.organisation_contacts;
  review jsonb;
  course_count bigint;
  dispatch_count bigint;
begin
  if not private.actor_active() then raise insufficient_privilege; end if;
  perform pg_advisory_xact_lock(hashtextextended('permanent-deletion',0));
  perform pg_advisory_xact_lock(hashtextextended('portal-user-activation',0));
  perform 1 from public.profiles where id=auth.uid() and active for share;
  perform 1 from public.user_roles where user_id=auth.uid() order by role for share;
  select * into plan from private.deletion_plans where id=p_plan_id and actor_id=auth.uid() and kind='organisation_contact' for update;
  if not found or plan.expires_at <= clock_timestamp() then raise exception 'Preview unavailable' using errcode='22023'; end if;
  if not private.deletion_authorized(plan.kind,plan.target_id) then raise insufficient_privilege; end if;
  if exists (select 1 from private.deletion_operations where plan_id=p_plan_id) then
    raise exception 'Deletion already confirmed' using errcode='40001';
  end if;

  -- Serialize assignment writers before checking the reviewed set. Lock the
  -- linked runs too, so their organisation cannot change during replacement.
  lock table private.company_dispatch_settings,private.course_workspace_settings in share row exclusive mode;
  perform 1 from public.course_runs r join private.course_workspace_settings s on s.run_id=r.id
    where s.contact_id=plan.target_id order by r.id for share of r;
  perform 1 from public.organisation_contacts where id in (plan.target_id,p_replacement_id) order by id for update;
  select * into source_contact from public.organisation_contacts where id=plan.target_id;
  if not found then raise exception 'Preview changed' using errcode='40001'; end if;
  if p_replacement_id is not null and (p_replacement_id = plan.target_id or not exists (
    select 1 from public.organisation_contacts where id=p_replacement_id
      and organisation_id=source_contact.organisation_id and archived_at is null
  )) then raise exception 'Invalid replacement' using errcode='22023'; end if;
  if plan.expires_at <= clock_timestamp() or private.deletion_snapshot(plan.kind,plan.target_id) is distinct from plan.snapshot then
    raise exception 'Preview changed' using errcode='40001';
  end if;
  review := plan.snapshot->'contact_reassignment';
  if not (review->>'compatible')::boolean or
    (review->>'course_count')::bigint + (review->>'company_default_count')::bigint = 0 then
    raise exception 'No eligible assignment transfer' using errcode='22023';
  end if;
  if exists (select 1 from public.organisation_contacts c where c.id in (plan.target_id,p_replacement_id)
      and private.deletion_row_fenced('public.organisation_contacts',to_jsonb(c)))
    or exists (select 1 from private.company_dispatch_settings s where s.contact_id=plan.target_id
      and private.deletion_row_fenced('private.company_dispatch_settings',to_jsonb(s)))
    or exists (select 1 from private.course_workspace_settings s where s.contact_id=plan.target_id
      and private.deletion_row_fenced('private.course_workspace_settings',to_jsonb(s))) then
    raise exception 'Deletion is pending' using errcode='55000';
  end if;

  update private.course_workspace_settings set contact_id=p_replacement_id,version=version+1 where contact_id=plan.target_id;
  get diagnostics course_count = row_count;
  update private.company_dispatch_settings set contact_id=p_replacement_id where contact_id=plan.target_id;
  get diagnostics dispatch_count = row_count;
  insert into public.audit_events(actor_id,action,resource_id,details)
    values(auth.uid(),'organisation.contact.reassigned',plan.target_id,jsonb_build_object(
      'plan_id',p_plan_id,'cleared',p_replacement_id is null,'course_count',course_count,'company_default_count',dispatch_count));
  delete from private.deletion_plans where id=p_plan_id;
  return jsonb_build_object('course_count',course_count,'company_default_count',dispatch_count);
end;
$$;

create function public.reassign_organisation_contact(p_plan_id uuid,p_replacement_id uuid)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.reassign_organisation_contact(p_plan_id,p_replacement_id)
$$;
revoke all on function public.reassign_organisation_contact(uuid,uuid),private.reassign_organisation_contact(uuid,uuid)
  from public,anon,authenticated,service_role;
grant execute on function public.reassign_organisation_contact(uuid,uuid),private.reassign_organisation_contact(uuid,uuid) to authenticated;
commit;
