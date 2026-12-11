begin;

do $migration$
declare
  definition text := pg_get_functiondef('private.course_offer_mail_payload(uuid,uuid)'::regprocedure);
  anchor constant text := '    ''internal'', job.company_internal, ''quote'',';
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Unexpected published course email context boundary';
  end if;
  execute replace(definition,anchor,$next$
    'period', (select jsonb_build_object('starts_at',min(slot.starts_at),'ends_at',max(slot.ends_at),
      'time_zone',job.time_zone) from public.job_sessions slot where slot.job_id = job.id),
    'internal', job.company_internal, 'quote',$next$);
end;
$migration$;

-- Supply a current course title only after the existing delivery checks pass.
-- Never copy chat text, invoice contents, or an arbitrary notification title.
do $migration$
declare
  definition text := pg_get_functiondef('private.prepare_notification_email(uuid,uuid)'::regprocedure);
  anchor constant text := ' return jsonb_build_object(''id'',o.id,''lease_token'',o.lease_token';
begin
  if cardinality(string_to_array(definition,anchor)) <> 2
    or cardinality(string_to_array(definition,'order_request uuid;')) <> 2 then
    raise exception 'Unexpected notification email context boundary';
  end if;
  definition := replace(definition,'order_request uuid;',
    'order_request uuid; course_heading text; course_job uuid;');
  definition := replace(definition,anchor,$next$
 if n.kind in ('academy_course_enrolled','course_schedule_changed') then
   select template.title into course_heading
   from public.course_runs run
   join public.course_templates template on template.id = run.template_id
   join public.course_enrolments enrolment on enrolment.course_run_id = run.id
     and enrolment.user_id = n.user_id and enrolment.status = 'enrolled'
   where run.id = n.resource_id and run.archived_at is null;
 elsif n.kind in ('claim_confirmed','claim_cancelled','session_reminder') then
   select job.title,job.id into course_heading,course_job from public.job_claims claim
   join public.jobs job on job.id = claim.job_id
   where claim.lecturer_id = n.user_id and claim.id = case
     when n.kind = 'session_reminder' then (select s.claim_id from public.assignment_sessions s where s.id = n.resource_id)
     else n.resource_id end;
 elsif n.kind in ('job_matching','job_reopened') then
   select job.title,job.id into course_heading,course_job from public.jobs job where job.id = n.resource_id;
 end if;
 return jsonb_build_object('id',o.id,'lease_token',o.lease_token$next$);
  if cardinality(string_to_array(definition,$last$    else '{}'::jsonb end;$last$)) <> 2 then
    raise exception 'Unexpected notification email envelope';
  end if;
  execute replace(definition,$last$    else '{}'::jsonb end;$last$,$extra$    else '{}'::jsonb end
  || case when course_heading is not null then
    jsonb_strip_nulls(jsonb_build_object('course_heading',left(btrim(course_heading),200),'course_job_id',course_job))
    else '{}'::jsonb end;$extra$);
end;
$migration$;

commit;
