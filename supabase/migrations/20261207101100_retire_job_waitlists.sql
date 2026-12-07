-- Retire new waitlist interest and alerts without deleting retained rows or
-- changing ordinary booking, cancellations, cover, or exact deletion review.
begin;

drop trigger if exists notify_job_waitlist on public.jobs;
drop function if exists private.notify_job_waitlist();

-- Old clients can only read their own retained state. Keep the existing
-- lecturer, company-block and title-redaction checks and the exact DTO shape.
create or replace function private.job_waitlist(p_job_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  job public.jobs;
begin
  if not private.lecturer_actor() then
    raise exception 'Lecturer account required' using errcode = '42501';
  end if;
  select offer.* into job
    from private.job_waitlist interest
    join public.jobs offer on offer.id = interest.job_id
    where interest.job_id = p_job_id and interest.user_id = auth.uid();
  if not found or private.job_lecturer_blocked(p_job_id, auth.uid()) then
    raise exception 'Waitlist unavailable' using errcode = '42501';
  end if;
  return jsonb_build_object(
    'job_id', job.id,
    'title', case when private.can_read_job(job.id) or
      (job.status in ('published', 'filled') and private.job_subject_matches(job.id, auth.uid()))
      then job.title else '' end,
    'joined', true,
    'can_join', false,
    'available', false
  );
end;
$$;

-- Permit explicit removal by the existing owner through an old client. New
-- interest fails uniformly for every eligible caller before any job lookup.
create or replace function private.set_job_waitlist(p_job_id uuid, p_join boolean) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
begin
  if not private.actor_active() or (p_join and not private.lecturer_actor()) then
    raise exception 'Lecturer account required' using errcode = '42501';
  end if;
  if p_join is null then
    raise exception 'Specify the existing withdrawal action' using errcode = '22023';
  end if;

  -- Suspension and role updates share this lock. Revalidate authority after
  -- acquiring it before modifying any of the caller's retained data.
  perform 1 from public.profiles where id = actor and active for share;
  if not private.actor_active() or (p_join and not private.lecturer_actor()) then
    raise exception 'Current active account and lecturer join authority required' using errcode = '42501';
  end if;
  if p_job_id is null then
    raise exception 'Waitlist unavailable' using errcode = '42501';
  end if;
  if p_join then
    raise exception 'Job waitlists are retired' using errcode = '0A000';
  end if;

  -- This is idempotent and only touches the caller's rows. Its redacted
  -- receipt cannot reveal whether the job or another person's interest exists.
  delete from private.job_waitlist where job_id = p_job_id and user_id = actor;
  delete from public.notifications
    where user_id = actor and kind = 'job_waitlist_available' and resource_id = p_job_id;
  return jsonb_build_object(
    'job_id', p_job_id, 'title', '', 'joined', false, 'can_join', false, 'available', false
  );
end;
$$;

commit;
