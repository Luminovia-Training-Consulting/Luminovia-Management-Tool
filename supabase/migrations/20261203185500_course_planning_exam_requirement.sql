begin;

-- A template supplies a default only. The private, versioned course setting
-- remains the source of truth once the run is created, including without LMS.
alter table public.course_templates add column exam_required boolean not null default false;

do $migration$
declare
  rule record;
  definition text;
begin
  for rule in select * from (values
    ('private.save_course_template(uuid,jsonb)',
      $old$'topic_ids','archived','owner_organisation_id'])$old$,
      $new$'topic_ids','archived','owner_organisation_id','exam_required'])$new$),
    ('private.save_course_template(uuid,jsonb)',
      $old$ delete from public.course_template_topics where template_id=target;$old$,
      $new$ if p_payload ? 'exam_required' then
  if jsonb_typeof(p_payload->'exam_required') is distinct from 'boolean' then
    raise exception 'Invalid course exam requirement' using errcode = '22023';
  end if;
  update public.course_templates set exam_required = (p_payload->>'exam_required')::boolean
  where id = target;
 end if;
 delete from public.course_template_topics where template_id=target;$new$),
    ('private.duplicate_course_template(uuid,text)',
      $old$prerequisites,building_block_id,building_block_source_id,owner_organisation_id)$old$,
      $new$prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required)$new$),
    ('private.duplicate_course_template(uuid,text)',
      $old$original.building_block_source_id,original.owner_organisation_id);$old$,
      $new$original.building_block_source_id,original.owner_organisation_id,original.exam_required);$new$),
    ('private.save_course_run(uuid,jsonb)',
      $old$'venue','sessions','published','archived','teaching_language'])$old$,
      $new$'venue','sessions','published','archived','teaching_language','exam_required'])$new$),
    ('private.save_course_run(uuid,jsonb)',
      $old$  return target;$old$,
      $new$  if p_id is null then
    if p_payload ? 'exam_required' and jsonb_typeof(p_payload->'exam_required') is distinct from 'boolean' then
      raise exception 'Invalid course exam requirement' using errcode = '22023';
    end if;
    -- An explicit false on creation overrides a true template default.
    insert into private.course_exam_settings(run_id, required, updated_by)
    select target, true, auth.uid()
    from public.course_runs run
    join public.course_templates template on template.id = run.template_id
    where run.id = target
      and coalesce((p_payload->>'exam_required')::boolean, template.exam_required);
  end if;
  return target;$new$),
    ('private.course_creator_draft_action(text,uuid,integer,jsonb)',
      $old$'sessions', 'teaching_language', 'operational_preset'])$old$,
      $new$'sessions', 'teaching_language', 'operational_preset', 'exam_required'])$new$)
  ) as rules(signature, existing, replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(rule.signature::regprocedure);
    if cardinality(string_to_array(definition, rule.existing)) <> 2 then
      raise exception 'Expected course exam integration point in %', rule.signature;
    end if;
    execute replace(definition, rule.existing, rule.replacement);
  end loop;
end;
$migration$;

notify pgrst, 'reload schema';
commit;
