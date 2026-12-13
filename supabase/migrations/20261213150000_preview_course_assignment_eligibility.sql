begin;

-- Notification recipients exclude the author and may be filtered by subject.
-- A publication review instead needs to know whether any active lecturer
-- could take all dates under the ordinary assignment rules, without an
-- exceptional grant. A quoted zero fee remains a valid offer.
do $migration$
declare
  definition text := pg_get_functiondef('private.course_offer_publication_preview(uuid)'::regprocedure);
  previous constant text := $old$'eligible', exists (select 1 from private.matching_job_lecturers(job.id))$old$;
begin
  if cardinality(string_to_array(definition,previous)) <> 2 then
    raise exception 'Unexpected course offer publication preview';
  end if;
  execute replace(definition,previous,$new$'eligible',
      run.archived_at is null
      and (job.claim_deadline is null or job.claim_deadline > statement_timestamp())
      and (select count(*) from public.job_claims claim
        where claim.job_id = job.id and claim.status = 'confirmed') < job.capacity
      and exists (
        select 1 from public.user_roles candidate
        where candidate.role in ('lecturer','senior_lecturer')
          and not private.emergency_source_lecturer(job.id,candidate.user_id)
          and not exists (select from public.job_claims claim
            where claim.job_id = job.id and claim.status = 'confirmed'
              and claim.lecturer_id = candidate.user_id)
          and private.assignment_replacement_eligibility(job.id,candidate.user_id,null) = 'eligible'
          and private.lecturer_job_quote(candidate.user_id,job.id) is not null
      )$new$);
end;
$migration$;

commit;
