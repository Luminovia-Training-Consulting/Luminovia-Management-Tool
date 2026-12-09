begin;

-- A filled block is checked against the rules that will apply during the
-- native replacement, when the job is briefly reopened inside the transaction.
create function private.training_block_replacement_eligible(p_job_id uuid, p_lecturer_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select coalesce((
    select not block.provisional and block.authorized_publication
      and job.status in ('published', 'filled')
      and (job.claim_deadline is null or job.claim_deadline > statement_timestamp())
      and not exists (select 1 from public.job_sessions s
        where s.job_id = job.id and s.starts_at <= statement_timestamp())
      and not private.job_lecturer_blocked(job.id, p_lecturer_id)
      and case qualification.state
        when 'completed' then true
        when 'qualified' then (
          exists (select 1 from private.training_block_responses response
            where response.job_id = job.id and response.lecturer_id = p_lecturer_id
              and response.response = 'reserved')
          and not private.training_first_block_in_progress(job.id, p_lecturer_id, false)
        )
        else false
      end
    from private.training_block_imports block
    join public.jobs job on job.id = block.job_id
    left join private.training_module_qualifications qualification
      on qualification.organisation_id = block.organisation_id
      and qualification.module_key = block.module_key and qualification.lecturer_id = p_lecturer_id
    where block.job_id = p_job_id
  ), true)
$$;

create function private.training_block_replacement_actor(p_job_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select not exists (select 1 from private.training_block_imports b where b.job_id = p_job_id)
    or (private.training_block_manager() and private.has_role(array['admin', 'management']))
$$;

revoke all on function private.training_block_replacement_eligible(uuid,uuid),
  private.training_block_replacement_actor(uuid) from public, anon, authenticated, service_role;

do $migration$
declare
  definition text;
  actor_check constant text :=
    'if not private.training_block_replacement_actor((select job_id from public.job_claims where id = p_claim_id)) then raise insufficient_privilege; end if;';
  candidate_match constant text :=
    'private.assignment_replacement_eligibility(job.id, profile.id, source.id) as eligibility';
  candidate_job constant text := 'select * into strict job from public.jobs where id = source.job_id;';
  replay_check constant text := '  select * into prior from private.job_lifecycle_requests where actor_id = actor and request_id = p_request_id;';
  load_lecturer constant text := '  if exists (select 1 from public.job_claims where lecturer_id = p_lecturer_id and idempotency_key = p_request_id) then';
  reopen_job constant text := $anchor$    update public.jobs set status = 'published' where id = job.id returning * into job;$anchor$;
begin
  definition := pg_get_functiondef('private.job_replacement_candidates(uuid,text)'::regprocedure);
  if cardinality(string_to_array(definition, candidate_match)) <> 2
    or cardinality(string_to_array(definition, candidate_job)) <> 2 then
    raise exception 'Expected the native whole-assignment candidate projection';
  end if;
  definition := replace(definition, candidate_job,
    candidate_job || E'\n  ' || actor_check);
  execute replace(definition, candidate_match, $sql$
    case when not private.training_block_replacement_eligible(job.id, profile.id)
      then 'not_eligible'
      else private.assignment_replacement_eligibility(job.id, profile.id, source.id)
    end as eligibility$sql$);

  definition := pg_get_functiondef('private.replace_job_lecturer(uuid,uuid,integer,integer,uuid,text)'::regprocedure);
  if cardinality(string_to_array(definition, replay_check)) <> 2
    or cardinality(string_to_array(definition, load_lecturer)) <> 2
    or cardinality(string_to_array(definition, reopen_job)) <> 2 then
    raise exception 'Expected the native atomic whole-assignment replacement';
  end if;
  -- Authorize before replay and use the native job version and lecturer
  -- locks. The approval is inside the native cancellation rollback block.
  definition := replace(definition, replay_check,
    '  ' || actor_check || E'\n' || replay_check);
  definition := replace(definition, load_lecturer, $sql$
  if not private.training_block_replacement_eligible(job.id, p_lecturer_id) then
    return jsonb_build_object('status', 'not_eligible');
  end if;
$sql$ || load_lecturer);
  execute replace(definition, reopen_job, $sql$
    -- The native cancellation temporarily revokes publication. Restore the
    -- authorization verified above for this locked job within the handover.
    update private.training_block_imports block set authorized_publication = true
      where block.job_id = job.id and not block.authorized_publication;
    insert into private.training_block_assignment_approvals(job_id, lecturer_id, request_id, approved_by, reason)
    select block.job_id, p_lecturer_id, p_request_id, actor, reason
      from private.training_block_imports block where block.job_id = job.id;
$sql$ || reopen_job);
end;
$migration$;

commit;
