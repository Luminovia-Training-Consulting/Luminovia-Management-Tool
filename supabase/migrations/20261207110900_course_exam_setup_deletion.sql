begin;

-- These three records belong to one run. Exam documents here are links to
-- retained file versions. Learner results, submissions and the files themselves
-- remain subject to their own deletion rules.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.deletion_course_owned_relations()'::regprocedure);
  anchor constant text := '(''private.course_prepared_days'', ''course_run_id'', ''public.course_runs''),';
  target regclass;
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the current course-owned deletion scope';
  end if;
  execute replace(definition,anchor,anchor || $relations$
    ('private.course_exam_settings', 'run_id', 'public.course_runs'),
    ('private.course_exam_preparation', 'run_id', 'public.course_runs'),
    ('private.course_exam_documents', 'run_id', 'public.course_runs'),$relations$);

  foreach target in array array['private.course_exam_settings'::regclass,
    'private.course_exam_preparation'::regclass, 'private.course_exam_documents'::regclass]
  loop
    if not exists (select from pg_catalog.pg_trigger where tgrelid=target and tgname='permanent_deletion_fence') then
      execute format('create trigger permanent_deletion_fence before insert or update or delete on %s
        for each row execute function private.guard_permanent_deletion()',target);
    end if;
  end loop;
end;
$migration$;

commit;
