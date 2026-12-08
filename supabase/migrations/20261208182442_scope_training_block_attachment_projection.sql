begin;

-- A clean source file may be shared by several training blocks. File-level
-- access through one confirmed assignment cannot disclose an attachment
-- relationship on a different offer. Require the exact offer's own release
-- and active assignment while retaining the existing exact-version checks.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.training_block_review(uuid)'::regprocedure);
  anchor constant text := $old$where link.job_id = job.id and private.training_block_attachment_access(v.document_id, v.id);$old$;
  scoped constant text := $new$where link.job_id = job.id and link.release_to_lecturers
      and exists (
        select 1 from public.job_claims claim
        where claim.job_id = job.id and claim.lecturer_id = actor and claim.status = 'confirmed'
      )
      and private.training_block_attachment_access(v.document_id, v.id);$new$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected training block attachment projection definition';
  end if;
  execute replace(definition, anchor, scoped);
end;
$migration$;

commit;
