begin;

-- Keep the participant's visible submit capability and the reservation gate
-- aligned on the same clean, current student paper.
create function private.course_exam_student_paper_available(p_run_id uuid, p_actor_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select exists (
    select 1 from private.course_exam_documents paper
    join public.document_versions version on version.id = paper.version_id
    join public.documents document on document.id = version.document_id
    where paper.run_id = p_run_id and paper.audience = 'students' and paper.removed_at is null
      and private.course_student_exam_paper_current_for(paper.id, p_actor_id)
      and version.status = 'clean' and version.sha256 is not null and document.deleted_at is null
      and not private.deletion_document_fenced(document.id)
  )
$$;

revoke all on function private.course_exam_student_paper_available(uuid,uuid)
from public, anon, authenticated, service_role;

do $migration$
declare
  reader text := pg_catalog.pg_get_functiondef('private.course_exam_state(uuid)'::regprocedure);
  writer text := pg_catalog.pg_get_functiondef('private.lock_timed_submission_upload(uuid,uuid,boolean)'::regprocedure);
  declaration constant text := '  draft jsonb;';
  projection constant text := '  if learner and submitted is null and private.course_timed_exam_open(p_run_id,statement_timestamp()) then';
  output_key constant text := $old$    'can_submit',coalesce(learner,false) and submitted is null and private.course_submission_write_enabled()
      and private.course_timed_exam_open(p_run_id,statement_timestamp()) and exists ($old$;
  upload_check constant text := $old$        or not exists(
          select 1 from private.course_exam_documents e
          join public.document_versions v on v.id=e.version_id
          join public.documents d on d.id=v.document_id
          where e.run_id=p_run_id and e.audience='students' and e.removed_at is null
            and private.course_student_exam_paper_current_for(e.id, p_actor_id)
            and v.status='clean' and v.sha256 is not null and d.deleted_at is null
            and not private.deletion_document_fenced(d.id)
        ))) then$old$;
begin
  if cardinality(string_to_array(reader, declaration)) <> 2
    or cardinality(string_to_array(reader, projection)) <> 2
    or cardinality(string_to_array(reader, output_key)) <> 2
    or cardinality(string_to_array(writer, upload_check)) <> 2 then
    raise exception 'Expected the active timed-exam participant projection and upload gate';
  end if;
  reader := replace(reader, declaration, declaration || ' student_paper_available boolean;');
  reader := replace(reader, projection, $new$
  if learner and private.course_timed_exam_open(p_run_id,statement_timestamp()) then
    student_paper_available := private.course_exam_student_paper_available(p_run_id, auth.uid());
  end if;
  if student_paper_available and submitted is null then$new$);
  execute replace(reader, output_key, $new$    'student_paper_available',student_paper_available,
    'can_submit',coalesce(student_paper_available,false) and submitted is null and private.course_submission_write_enabled()
      and exists ($new$);
  execute replace(writer, upload_check,
    '        or not private.course_exam_student_paper_available(p_run_id, p_actor_id))) then');
end;
$migration$;

notify pgrst, 'reload schema';
commit;
