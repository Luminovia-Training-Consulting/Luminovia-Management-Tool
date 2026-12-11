begin;

-- A reviewed account can staff this one internal course during the import
-- transaction. It gains no company membership or eligibility for other offers.
create table private.course_json_staffing_context (
  transaction_id xid8 not null,
  course_run_id uuid not null,
  lecturer_id uuid not null,
  primary key (transaction_id, course_run_id)
);
alter table private.course_json_staffing_context enable row level security;
revoke all on private.course_json_staffing_context from public, anon, authenticated, service_role;

create function private.course_json_direct_staffing(p_run uuid, p_lecturer uuid default null)
returns boolean language sql stable security definer set search_path = '' as $$
  select exists (
    select 1 from private.course_json_staffing_context context
    where context.transaction_id = pg_catalog.pg_current_xact_id_if_assigned()
      and context.course_run_id = p_run
      and (p_lecturer is null or context.lecturer_id = p_lecturer)
  );
$$;
revoke all on function private.course_json_direct_staffing(uuid,uuid) from public, anon, authenticated, service_role;

-- Reuse the ordinary staffing, contract, availability and explicit company
-- block checks. Only the roster membership gate admits the selected account.
do $migration$
declare
  rule record;
  definition text;
begin
  for rule in select * from (values
    ('private.course_json_lecturer_candidates(uuid[],uuid[],text,integer)',
      $old$  if p_roster_organisation_ids is null or p_marketplace_organisation_ids is null$old$,
      $new$  if p_roster_organisation_ids = '{}'::uuid[] and p_marketplace_organisation_ids = '{}'::uuid[] then
    return private.course_json_marketplace_lecturer_candidates('{}'::uuid[],p_search,p_limit);
  end if;
  if p_roster_organisation_ids is null or p_marketplace_organisation_ids is null$new$),
    ('private.create_course_run_job_priced(uuid,jsonb,numeric,uuid,boolean)',
      $old$if internal_only and not exists (select 1 from private.active_company_lecturers(o.id)) then$old$,
      $new$if internal_only and not private.course_json_direct_staffing(r.id)
        and not exists (select 1 from private.active_company_lecturers(o.id)) then$new$),
    ('private.guard_company_internal_job()',
      $old$if not found or not exists (select 1 from private.active_company_lecturers(company)) then$old$,
      $new$if not found or (not private.course_json_direct_staffing(new.course_run_id)
      and not exists (select 1 from private.active_company_lecturers(company))) then$new$),
    ('private.job_lecturer_blocked(uuid,uuid)',
      $old$where job.id = p_job_id and (job.company_internal or run.own_lecturers_only)$old$,
      $new$where job.id = p_job_id and (job.company_internal or run.own_lecturers_only)
      and not private.course_json_direct_staffing(run.id,p_lecturer_id)$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)',
      $old$lecturer_id := private.course_json_assignee_id(p_offer->'assignee',true);$old$,
      $new$lecturer_id := private.course_json_assignee_id(p_offer->'assignee',true);
    if company_only and p_offer->'assignee' ? 'account_id' then
      insert into private.course_json_staffing_context values (pg_catalog.pg_current_xact_id(),p_run_id,lecturer_id);
    end if;$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)',
      $old$return job_id;$old$,
      $new$delete from private.course_json_staffing_context context
    where context.transaction_id = pg_catalog.pg_current_xact_id_if_assigned() and context.course_run_id = p_run_id;
  return job_id;$new$),
    ('private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)',
      $old$lecturer := private.course_json_assignee_id(p_offer->'assignee',true);$old$,
      $new$lecturer := private.course_json_assignee_id(p_offer->'assignee',true);
  if p_offer->'assignee' ? 'account_id' then
    insert into private.course_json_staffing_context values (pg_catalog.pg_current_xact_id(),p_run_id,lecturer);
  end if;$new$),
    ('private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)',
      $old$if not exists (select from private.active_company_lecturers(company.id) member where member.id = lecturer) then$old$,
      $new$if not private.course_json_direct_staffing(p_run_id,lecturer) and not exists (
    select from private.active_company_lecturers(company.id) member where member.id = lecturer
  ) then$new$),
    ('private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)',
      $old$return recorded_job_id;$old$,
      $new$delete from private.course_json_staffing_context context
    where context.transaction_id = pg_catalog.pg_current_xact_id_if_assigned() and context.course_run_id = p_run_id;
  return recorded_job_id;$new$)
  ) as patches(signature, before, after)
  loop
    definition := pg_get_functiondef(rule.signature::regprocedure);
    if cardinality(string_to_array(definition,rule.before)) <> 2 then
      raise exception 'Unexpected direct platform staffing boundary: %',rule.signature;
    end if;
    execute replace(definition,rule.before,rule.after);
  end loop;
end;
$migration$;

commit;
