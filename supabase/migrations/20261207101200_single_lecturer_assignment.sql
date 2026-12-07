begin;

-- Close unused positions without changing confirmed allocations, their
-- session history, or any of the financial snapshots captured at acceptance.
with retained as (
  select j.id, greatest(1, count(c.id))::integer as capacity
  from public.jobs j
  left join public.job_claims c on c.job_id = j.id and c.status = 'confirmed'
  where j.capacity > 1
  group by j.id
)
update public.jobs j
set capacity = retained.capacity
from retained
where j.id = retained.id and j.capacity is distinct from retained.capacity;

create function private.keep_single_lecturer_capacity()
returns trigger language plpgsql security definer set search_path = '' as $$
declare
  retained_lecturers integer;
begin
  if tg_op = 'INSERT' then
    -- Older copy flows can copy a legacy order with several booked lecturers.
    -- Its independent new draft always has one position.
    new.capacity := 1;
  else
    if new.capacity is distinct from old.capacity and new.capacity is distinct from 1 then
      raise exception 'An assignment has exactly one lecturer position' using errcode = '22023';
    end if;
    if old.capacity > 1 then
      -- Legacy positions disappear as their existing bookings are released.
      select count(*)::integer into retained_lecturers
      from public.job_claims where job_id = old.id and status = 'confirmed';
      new.capacity := greatest(1, retained_lecturers);
      if retained_lecturers > 0 and old.status in ('published', 'filled') and new.status = 'draft' then
        -- Historical cancellations use a draft as an intermediate state before
        -- reopening. Keep the existing published/filled state with zero vacancies
        -- while another lecturer still holds the assignment.
        new.status := old.status;
      end if;
    end if;
  end if;
  return new;
end;
$$;
revoke all on function private.keep_single_lecturer_capacity() from public, anon, authenticated, service_role;
create trigger keep_single_lecturer_capacity
before insert or update on public.jobs
for each row execute function private.keep_single_lecturer_capacity();

-- All assignment entry points already take this job lock, including the
-- self-service, direct staff, and whole-assignment replacement transactions.
-- The trigger additionally protects privileged inserts and reactivations.
create or replace function private.check_claim_capacity()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  if new.status <> 'confirmed' then return new; end if;
  if tg_op = 'UPDATE' then
    if old.status = 'confirmed' then return new; end if;
  end if;
  perform 1 from public.jobs where id = new.job_id for update;
  if exists (
    select 1 from public.job_claims
    where job_id = new.job_id and status = 'confirmed' and id <> new.id
  ) then
    raise exception 'This assignment already has a confirmed lecturer' using errcode = '23514';
  end if;
  return new;
end;
$$;

-- Keep receipts, authorisation, and existing course-wide amendment workflows
-- in their owning functions. Only reject new individual changes to an
-- already confirmed fee, agreement, or standalone assignment schedule.
do $migration$
declare
  definition text;
  marker constant text := 'result=private.assignment_change_retry(p_request_id,payload);if result is not null then return result;end if;';
  guard constant text := $guard$
 if p_id is null and not customer and (
   (p_payload->'changes') ?| array['amount','total_amount','rate_unit','terms']
   or ((p_payload->'changes') ? 'sessions' and not exists (
     select 1 from public.job_claims claim join public.jobs job on job.id = claim.job_id
     where claim.id = p_claim_id and job.course_run_id is not null and private.has_permission('jobs.manage')
   ))
 ) then
  raise exception 'Individual agreements are fixed once an assignment is confirmed' using errcode = '22023';
 end if; $guard$;
  course_receipt_marker constant text := $mark$ if exists(select 1 from private.client_course_requests where requested_by=auth.uid() and client_id=p_client_id) then$mark$;
  standalone_receipt_marker constant text := $mark$ if p_payload?'gross_amount' or p_payload?'gross_total_amount' then$mark$;
  capacity_error constant text := $guard$
 if positions <> 1 then
  raise exception 'An assignment has exactly one lecturer position' using errcode = '22023';
 end if;
$guard$;
  capacity_flag constant text := $flag$'can_set_capacity',manager and j.capacity_basis='per_position' and not exists(select 1 from public.job_claims where job_id=j.id)$flag$;
  partial_cover constant text := $projection$,
    'partial_replaceable_claim_ids', case when manager and private.has_permission('finance.manage')
      and (select edition from private.installation_identity) = 'internal' then coalesce((
      select jsonb_agg(claim.id order by claim.id)
      from public.job_claims claim
      where claim.job_id = j.id and private.can_replace_part_of_assignment(claim)
        and exists (select 1 from public.assignment_sessions slot
          where slot.claim_id = claim.id and slot.released_at is null and slot.starts_at > now()
            and not exists (select 1 from private.teaching_timesheets sheet where sheet.session_id = slot.id)
            and not exists (select 1 from private.delivery_records delivery where delivery.session_id = slot.id
              and delivery.latest_submission_id is not null))
    ), '[]'::jsonb) else '[]'::jsonb end$projection$;

begin
  definition := pg_get_functiondef('private.save_assignment_change(uuid,uuid,jsonb,integer,uuid)'::regprocedure);
  if cardinality(string_to_array(definition, marker)) <> 2 then
    raise exception 'Expected the assignment change retry guard';
  end if;
  execute replace(definition, marker, marker || guard);

  definition := pg_get_functiondef('private.create_course_run_job(uuid,jsonb,numeric,uuid)'::regprocedure);
  if cardinality(string_to_array(definition, course_receipt_marker)) <> 2 then
    raise exception 'Expected the course order creation receipt';
  end if;
  definition := replace(definition, 'Course offer needs 1 to 20 positions', 'An assignment has exactly one lecturer position');
  execute replace(definition, course_receipt_marker, capacity_error || course_receipt_marker);

  definition := pg_get_functiondef('private.create_capacity_job(jsonb,integer,uuid,uuid,numeric)'::regprocedure);
  if cardinality(string_to_array(definition, standalone_receipt_marker)) <> 2 then
    raise exception 'Expected the standalone order creation receipt';
  end if;
  definition := replace(definition, 'One to twenty explicitly priced positions required',
    'Invalid single-lecturer assignment request');
  execute replace(definition, standalone_receipt_marker,
    replace(capacity_error, 'positions <> 1', 'p_capacity <> 1') || standalone_receipt_marker);

  definition := pg_get_functiondef('private.job_lifecycle(uuid)'::regprocedure);
  if cardinality(string_to_array(definition, capacity_flag)) <> 2
    or cardinality(string_to_array(definition, partial_cover)) <> 2 then
    raise exception 'Expected the existing job lifecycle capability projection';
  end if;
  definition := replace(definition, capacity_flag, $new$'can_set_capacity',false$new$);
  execute replace(definition, partial_cover, '');

  -- A grandfathered order with concurrent lecturers can still be cancelled
  -- or settled. It cannot confirm another lecturer until one position remains.
  definition := pg_get_functiondef('private.can_replace_job_lecturer(public.job_claims)'::regprocedure);
  if cardinality(string_to_array(definition, $status$select p_claim.status = 'confirmed'$status$)) <> 2 then
    raise exception 'Expected the existing whole-assignment replacement eligibility';
  end if;
  execute replace(definition, $status$select p_claim.status = 'confirmed'$status$, $status$select p_claim.status = 'confirmed'
    and not exists (select 1 from public.job_claims other
      where other.job_id = p_claim.job_id and other.status = 'confirmed' and other.id <> p_claim.id)$status$);
end
$migration$;

-- Selected-session replacement is retired. Keep the existing cover records
-- for audit and settlement, along with separate course incident reporting.
drop function public.set_job_capacity(uuid, integer, integer, uuid);
drop function private.set_job_capacity(uuid, integer, integer, uuid);
drop function public.partial_replacement_options(uuid, text);
drop function public.replace_teaching_sessions(uuid, integer, uuid[], uuid, text, text, text, uuid);
drop function private.partial_replacement_options(uuid, text);
drop function private.replace_teaching_sessions(uuid, integer, uuid[], uuid, text, text, text, uuid);
drop function private.can_replace_part_of_assignment(public.job_claims);

commit;
