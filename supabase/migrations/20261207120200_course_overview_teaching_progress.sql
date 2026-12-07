begin;

-- Extend the course rows after the existing actor and organisation checks.
-- Both counts describe elapsed scheduled sessions, independent of attendance or grades.
do $migration$
declare
  definition text := pg_get_functiondef('private.my_course_workspaces()'::regprocedure);
  previous text := 'min(session.starts_at) starts_at, max(session.ends_at) ends_at,';
  additions text := $sql$
        count(session.id) as session_count,
        count(session.id) filter (where session.ends_at <= statement_timestamp()) as elapsed_session_count,
        array(
          select instructor.display_name
          from public.profiles instructor
          where instructor.active and exists (
            select 1 from public.jobs job
            join public.job_claims claim on claim.job_id = job.id
            where job.course_run_id = run.id and claim.lecturer_id = instructor.id
              and claim.status = 'confirmed'
              and ((select edition from private.installation_identity) = 'internal' or exists (
                select 1 from private.academy_course_instructors assignment
                where assignment.course_id = run.id and assignment.claim_id = claim.id
                  and assignment.instructor_id = instructor.id and assignment.released_at is null
              ))
          )
          order by instructor.display_name, instructor.id
        ) as instructor_names,$sql$;
begin
  if position(previous in definition) = 0 then
    raise exception 'Unrecognised course workspace catalogue definition';
  end if;
  execute replace(definition, previous, previous || additions);
end;
$migration$;

commit;
