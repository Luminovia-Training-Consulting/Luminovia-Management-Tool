begin;

do $$
declare definition text := pg_get_functiondef('private.course_lesson_log_item(uuid,text,boolean)'::regprocedure);
declare sign_definition text := pg_get_functiondef('private.sign_course_lesson_log(uuid,integer,timestamptz,timestamptz,text,text,uuid)'::regprocedure);
declare available constant text := 'and session.ends_at <= statement_timestamp() and run.archived_at is null as can_sign';
declare request_lock constant text := $lock$  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(
    'course-lesson-log:'$lock$;
declare before_revision constant text := '  select coalesce(max(revision), 0) into latest_revision';
begin
  if strpos(definition, available) = 0 or strpos(sign_definition, request_lock) = 0
    or strpos(sign_definition, before_revision) = 0 then raise exception 'Unexpected course lesson log scope'; end if;
  execute replace(definition, available, $scope$and session.ends_at <= statement_timestamp() and run.archived_at is null
      and not private.course_lecturer_blocked(run.id, claim.lecturer_id) as can_sign$scope$);

  -- The company restriction uses this actor lock before changing the scope.
  -- Exact receipts of earlier signatures and own signed history remain readable.
  sign_definition := replace(sign_definition, request_lock,
    '  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(auth.uid()::text, 0));' || E'\n' || request_lock);
  execute replace(sign_definition, before_revision, $scope$  if private.course_lecturer_blocked(run.id, auth.uid()) then
    raise insufficient_privilege using message = 'Current course access required';
  end if;

$scope$ || before_revision);
end;
$$;

-- Teaching access is current. Management can still inspect retained grades and
-- completion facts for its courses, using the existing enrolment boundary.
do $$
declare target text;
declare definition text;
declare gate text;
declare predicate text;
declare subject text;
begin
  for target, gate, subject in values
    ('private.course_gradebook_projection(uuid,integer,integer)', 'membership.status in (''enrolled'', ''completed'')', 'membership.user_id'),
    ('private.course_gradebook_export(uuid)', 'membership.status in (''enrolled'', ''completed'')', 'membership.user_id'),
    ('private.course_gradebook_history(uuid,uuid,integer,integer)', 'membership.status in (''enrolled'', ''completed'')', 'target_user'),
    ('private.course_weighted_gradebook(uuid,uuid,integer)', 'status in (''enrolled'',''completed'')', 'target_user'),
    ('private.course_completion_status(uuid,uuid)', 'enrolment.status in (''enrolled'', ''completed'')', 'target_user')
  loop
    definition := pg_get_functiondef(target::regprocedure);
    if strpos(definition, gate) = 0 then raise exception 'Unexpected course result scope for %', target; end if;
    predicate := format($selector$%s
      and ((context->>'manager')::boolean or private.current_course_company_participant(p_run_id, %s))$selector$, gate, subject);
    execute replace(definition, gate, predicate);
  end loop;
end;
$$;

commit;
