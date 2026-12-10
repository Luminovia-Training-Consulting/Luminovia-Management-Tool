begin;

-- Authorize the exact course and each linked job independently. Company
-- readers never receive assignment snapshots, lecturer data or pricing.
create function private.company_course_assignments(p_course_run_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  company_id uuid;
  course_archived boolean;
begin
  if not private.actor_active() then raise insufficient_privilege; end if;

  select run.organisation_id, run.archived_at is not null
    into company_id, course_archived
  from public.course_runs run
  where run.id = p_course_run_id;
  if not found or not coalesce(private.client_has_organisation(company_id), false) then
    raise insufficient_privilege;
  end if;

  -- Mirror the request desk's qualifying company candidates. Archived,
  -- cancelled and unassigned jobs remain visible as history, without actions.
  return (
    select coalesce(jsonb_agg(jsonb_build_object(
      'id', job.id,
      'title', job.title,
      'can_request_change', not course_archived
        and job.status in ('published', 'filled') and exists (
          select 1 from public.job_claims claim
          where claim.job_id = job.id and claim.status = 'confirmed'
            and private.company_assignment_change_organisation(claim.id) = company_id
            and not private.assignment_change_staff_access(claim.id)
            and private.company_assignment_change_eligible(claim.id)
            and (not private.course_schedule_requires_group(job.course_run_id)
              or private.shared_linked_schedule_editable(job.course_run_id))
        )
    ) order by job.created_at desc, job.id), '[]'::jsonb)
    from public.jobs job
    where job.course_run_id = p_course_run_id
      and private.job_dispatch_company_actor(job.id)
  );
end;
$$;

create function public.company_course_assignments(p_course_run_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.company_course_assignments(p_course_run_id);
$$;

revoke all on function private.company_course_assignments(uuid), public.company_course_assignments(uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.company_course_assignments(uuid), public.company_course_assignments(uuid)
  to authenticated;

notify pgrst, 'reload schema';
commit;
