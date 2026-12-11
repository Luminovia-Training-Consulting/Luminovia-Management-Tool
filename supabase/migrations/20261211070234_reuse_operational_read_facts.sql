begin;

-- Every returned amount and rate uses the same accepted facts. Both schedule
-- representations read the same active allocations in the same order.
CREATE OR REPLACE FUNCTION private.assignment_change_source(p_claim uuid)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET "TimeZone" TO 'UTC'
AS $function$
 select jsonb_build_object('claim_id',c.id,'job_id',j.id,'course_run_id',j.course_run_id,'lecturer_id',c.lecturer_id,
 'title',j.title,'time_zone',j.time_zone,'delivery_type',j.delivery_type,'location',j.location,'scope',j.description,
 'amount',(effective.current_assignment->>'amount')::numeric,'total_amount',(effective.current_assignment->>'total_amount')::numeric,
 'currency',c.currency,'rate_unit',effective.current_assignment->>'rate_unit','terms',effective.current_assignment->>'terms',
 'cancel',false,'job_version',j.lifecycle_version,'claim_status',c.status,'readiness',private.assignment_change_readiness(j.course_run_id),
 'amendment_version',coalesce((select max(version) from private.assignment_amendments a where a.claim_id=c.id),0),
 'sessions',coalesce(session_rows.active_intervals,'[]'::jsonb),
 'session_evidence',coalesce(session_rows.active_rows,'[]'::jsonb),
 'offer_sessions',coalesce((select jsonb_agg(to_jsonb(s) order by s.starts_at,s.id) from public.job_sessions s where s.job_id=j.id),'[]'::jsonb))
 from public.job_claims c join public.jobs j on j.id=c.job_id
 cross join lateral (
   select private.effective_assignment(c.id) as current_assignment offset 0
 ) effective
 cross join lateral (
   select jsonb_agg(jsonb_build_object('starts_at',s.starts_at,'ends_at',s.ends_at)
       order by s.starts_at,s.id) as active_intervals,
     jsonb_agg(to_jsonb(s) order by s.starts_at,s.id) as active_rows
   from public.assignment_sessions s where s.claim_id=c.id and s.released_at is null
 ) session_rows
 where c.id=p_claim;
$function$;

-- Resolve current customer disclosure once after the existing access checks.
CREATE OR REPLACE FUNCTION private.job_briefing(p_job_id uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
  briefing private.job_briefings;
  job public.jobs;
  manager boolean := private.has_permission('jobs.manage');
  customer_visible boolean;
  has_contact boolean;
  contact_visible boolean;
begin
  if not private.actor_active() or not private.can_read_job(p_job_id)
    or not (manager or private.lecturer_actor()) then
    raise exception 'Job briefing access denied' using errcode = '42501';
  end if;
  select * into job from public.jobs where id = p_job_id;
  if job.id is null then
    raise exception 'Job briefing access denied' using errcode = '42501';
  end if;
  select * into briefing from private.job_briefings where job_id = p_job_id;
  customer_visible := private.can_read_assignment_customer(job.id);
  has_contact := customer_visible
    and coalesce(concat(briefing.contact_name,briefing.contact_email,briefing.contact_phone,briefing.contact_description)<>'',false);
  contact_visible := has_contact and (
    manager
    or briefing.contact_visibility = 'offer_viewers'
    or exists(select 1 from public.job_claims c where c.job_id = p_job_id
      and c.lecturer_id = auth.uid() and c.status = 'confirmed')
  );
  return jsonb_build_object(
    'version', coalesce(briefing.version, 0),
    'reference_url', case when customer_visible then coalesce(briefing.reference_url,'') else '' end,
    'reference_label', case when customer_visible then coalesce(briefing.reference_label,'') else '' end,
    'reference_description', case when customer_visible then coalesce(briefing.reference_description,'') else '' end,
    'contact_name', case when contact_visible then briefing.contact_name else '' end,
    'contact_email', case when contact_visible then briefing.contact_email else '' end,
    'contact_phone', case when contact_visible then briefing.contact_phone else '' end,
    'contact_description', case when contact_visible then briefing.contact_description else '' end,
    'contact_visibility', coalesce(briefing.contact_visibility, 'after_claim'),
    'has_contact', has_contact,
    'fallback_contact', case when customer_visible and not has_contact and (
      manager or exists(select 1 from public.job_claims claim where claim.job_id = job.id
        and claim.lecturer_id = auth.uid() and claim.status = 'confirmed')
    ) then private.course_job_contact(job.course_run_id) end,
    'contact_visible', contact_visible,
    'can_manage', manager,
    'can_edit', manager and job.status <> 'archived'
  );
end;
$function$;

-- This exact spelling is the table default. PostgreSQL resolves it directly.
-- All other spelling and alias checks retain the catalog allowlist.
create or replace function private.validate_time_zone()
returns trigger language plpgsql set search_path = '' as $$
begin
  if new.time_zone = 'Europe/Berlin' then
    perform pg_catalog.timezone(new.time_zone, current_timestamp);
  elsif not exists (
    select 1 from pg_catalog.pg_timezone_names where name = new.time_zone
  ) then
    raise exception 'Invalid IANA time zone' using errcode = '22023';
  end if;
  return new;
end;
$$;

-- Reuse the current staff directory and preserve exact-course access.
CREATE OR REPLACE FUNCTION private.course_start_planning(p_course_run_id uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
  managing boolean := private.has_permission('courses.manage');
  result jsonb;
begin
  if not private.actor_active()
     or (p_course_run_id is null and not managing)
     or (p_course_run_id is not null and not private.readiness_access(p_course_run_id)) then
    raise insufficient_privilege;
  end if;
  with potential_runs as materialized (
    select p_course_run_id as id where p_course_run_id is not null
    union all
    select distinct session.course_run_id
    from public.course_sessions session
    -- The calendar-window index bounds the dates before each earliest-session lookup.
    where p_course_run_id is null
      and session.starts_at between now() - interval '1 day' and now() + interval '7 days'
      and session.ends_at > now() - interval '1 day'
  ), staff as materialized (
    select * from private.course_start_staff()
  ), candidates as materialized (
    select run.id, first_session.starts_at
    from potential_runs candidate
    join public.course_runs run on run.id = candidate.id
    cross join lateral (
      select min(session.starts_at) as starts_at
      from public.course_sessions session where session.course_run_id = run.id
    ) first_session
    where run.archived_at is null and (
      run.id = p_course_run_id
      or (p_course_run_id is null and first_session.starts_at
        between now() - interval '1 day' and now() + interval '7 days'
        and (run.published or exists (
          select 1 from public.jobs job where job.course_run_id = run.id
          and job.status in ('published', 'filled')
        )))
    )
    order by first_session.starts_at nulls last, run.id
  ), snapshots as materialized (
    select candidate.id, candidate.starts_at, projected.readiness
    from candidates candidate
    cross join lateral (
      select private.readiness_snapshot(candidate.id) as readiness offset 0
    ) projected
    -- Completed courses cannot consume the slots reserved for outstanding work.
    where p_course_run_id is not null or projected.readiness->>'status' not in ('ready', 'completed')
    order by candidate.starts_at nulls last, candidate.id
    limit 100
  )
  select jsonb_build_object(
    'items', coalesce(jsonb_agg(jsonb_build_object(
    'id', item.id, 'title', item.readiness->>'title',
    'starts_at', item.starts_at, 'time_zone', item.readiness->>'time_zone',
    'deadline', due.deadline,
    'status', case when item.starts_at is null then 'unscheduled'
                   when item.readiness->>'status' in ('ready','completed') then 'ready'
                   when due.deadline <= now() then 'overdue' else 'pending' end,
    'missing', (select coalesce(jsonb_agg(requirement->>'code'), '[]'::jsonb)
      from jsonb_array_elements(item.readiness->'checks') requirement
      where (requirement->>'applicable')::boolean and not (requirement->>'complete')::boolean),
    'responsible', coalesce(responsible.name, teachers.names),
    'backup', backup.name,
    'version', coalesce(policy.version, 0),
    'responsible_id', case when managing then responsible.id end,
    'backup_id', case when managing then backup.id end
    ) order by item.starts_at nulls last, item.id), '[]'::jsonb),
    'can_manage', managing,
    'staff', case when managing and p_course_run_id is not null then coalesce(
      (select jsonb_agg(to_jsonb(person) order by person.name, person.id) from staff person), '[]'::jsonb)
      else '[]'::jsonb end
  ) into result
  from snapshots item
  left join private.course_start_policies policy on policy.course_run_id = item.id
  left join private.course_readiness_settings prep on prep.course_run_id = item.id
  left join staff responsible on responsible.id = policy.responsible_user_id
  left join staff backup on backup.id = policy.backup_user_id
  left join lateral (
    -- Names were already scoped in the readiness snapshot from which we read.
    select string_agg(distinct person->>'display_name', ', ' order by person->>'display_name') as names
    from jsonb_array_elements(item.readiness->'prepared_days') person
  ) teachers on responsible.id is null
  cross join lateral (
    select least(prep.preparation_deadline, item.starts_at - interval '24 hours') as deadline
  ) due;

  return result;
end;
$function$;

commit;
