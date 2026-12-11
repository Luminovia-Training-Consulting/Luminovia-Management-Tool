begin;

-- A receipt still prevents ordinary replay from resurrecting a deleted target.
-- Distinguish that case so the operator can explicitly start a new, checked import.
do $migration$
declare
  definition text := pg_get_functiondef('private.import_course_json(uuid,uuid,jsonb,boolean)'::regprocedure);
  previous text := $old$    if receipt.request_digest <> request_digest
        or (receipt.template_id is not null and not exists (select from public.course_templates where id = receipt.template_id))
        or (receipt.course_run_id is not null and not exists (select from public.course_runs where id = receipt.course_run_id))
        or (receipt.job_id is not null and (not private.has_permission('jobs.manage')
          or not exists (select from public.jobs where id = receipt.job_id))) then
      raise exception 'Course exchange request changed or is no longer available' using errcode = 'PT409';
    end if;$old$;
begin
  if cardinality(string_to_array(definition,previous)) <> 2 then
    raise exception 'Unexpected course exchange receipt boundary';
  end if;
  execute replace(definition,previous,$new$    if receipt.request_digest <> request_digest then
      raise exception 'Course exchange request changed or is no longer available' using errcode = 'PT409';
    end if;
    if receipt.job_id is not null and not private.has_permission('jobs.manage') then
      raise insufficient_privilege;
    end if;
    if (receipt.template_id is not null and not exists (select from public.course_templates where id = receipt.template_id))
        or (receipt.course_run_id is not null and not exists (select from public.course_runs where id = receipt.course_run_id))
        or (receipt.job_id is not null and not exists (select from public.jobs where id = receipt.job_id)) then
      if (receipt.course_run_id is not null or receipt.job_id is not null)
          and not exists (select from public.course_runs where id = receipt.course_run_id)
          and not exists (select from public.jobs where id = receipt.job_id)
        or (receipt.course_run_id is null and receipt.job_id is null) then
        raise exception 'course_json_targets_removed' using errcode = 'PT410';
      end if;
      raise exception 'course_json_targets_partial' using errcode = 'PT409';
    end if;$new$);
end;
$migration$;

commit;
