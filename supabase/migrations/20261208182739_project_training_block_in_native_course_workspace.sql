begin;

-- Keep native workspace authorization and edition handling as the outer
-- boundary. Return only the job identity attached to this exact course for
-- a reviewer with both management permissions or its confirmed lecturer.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.course_workspace_with_meeting_link(uuid,text)'::regprocedure);
  anchor constant text := $old$  return workspace;$old$;
  scoped constant text := $new$  if (select edition from private.installation_identity) = 'internal' then
    workspace := workspace || coalesce((
      select jsonb_build_object('training_block_job_id', block.job_id)
      from private.training_block_imports block
      where block.course_run_id = p_run_id and (
        ((workspace#>>'{access,manager}')::boolean and private.training_block_manager())
        or (
          (workspace#>>'{access,teacher}')::boolean and private.lecturer_actor()
          and private.can_read_job(block.job_id)
          and exists (
            select 1 from public.job_claims claim
            where claim.job_id = block.job_id and claim.lecturer_id = auth.uid()
              and claim.status = 'confirmed'
          )
        )
      )
    ), '{}'::jsonb);
  end if;
  return workspace;$new$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected training block workspace projection definition';
  end if;
  execute replace(definition, anchor, scoped);
end;
$migration$;

commit;
