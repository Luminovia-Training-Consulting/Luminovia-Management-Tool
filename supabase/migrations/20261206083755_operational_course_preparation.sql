begin;

-- Keep previously reviewed dates and individual material receipts. A new review
-- additionally binds the actual staffing record so a later reassignment is visible.
alter table private.course_readiness_settings add column confirmed_staffing text;

create table private.course_access_preparation (
  course_run_id uuid not null references public.course_runs(id) on delete cascade,
  lecturer_id uuid not null references public.profiles(id) on delete cascade,
  access_key text not null,
  confirmed_at timestamptz not null default clock_timestamp(),
  primary key (course_run_id, lecturer_id)
);

create index course_access_preparation_lecturer on private.course_access_preparation(lecturer_id);
alter table private.course_access_preparation enable row level security;
revoke all on private.course_access_preparation from public, anon, authenticated, service_role;

-- A scheduled interval counts as staffed when it has a current, exactly matching
-- allocation. The signature also changes when one of the lecturers is replaced.
create function private.course_readiness_staffing(p_run uuid)
returns table(complete boolean, staffing_key text)
language sql stable set search_path = '' as $$
  with session_staff as (
    select session.id, staff.lecturers
    from public.course_sessions session
    left join lateral (
      select array_agg(distinct claim.lecturer_id order by claim.lecturer_id) as lecturers
      from public.job_sessions slot
      join public.jobs job on job.id = slot.job_id and job.course_run_id = p_run
        and job.status <> 'archived'
      join public.job_claims claim on claim.job_id = job.id and claim.status = 'confirmed'
      join public.profiles lecturer on lecturer.id = claim.lecturer_id and lecturer.active
      join public.assignment_sessions allocation on allocation.claim_id = claim.id
        and allocation.released_at is null
        and allocation.starts_at = session.starts_at and allocation.ends_at = session.ends_at
      where (slot.course_session_id = session.id or slot.course_session_id is null)
        and slot.starts_at = session.starts_at and slot.ends_at = session.ends_at
    ) staff on true
    where session.course_run_id = p_run
  )
  select coalesce(bool_and(lecturers is not null), false),
    md5(coalesce(string_agg(id::text || ':' || coalesce(lecturers::text, ''), '|' order by id), ''))
  from session_staff;
$$;

-- Reconfirm after a change to the reviewable access details or the lecturer's
-- allocation. The key stays opaque to the caller and carries no contact data.
create function private.course_lecturer_access_key(
  p_run uuid, p_lecturer uuid, p_delivery jsonb
) returns text language sql stable set search_path = '' as $$
  select case when count(*) > 0 and (p_delivery->>'ready')::boolean then md5(p_delivery::text || ':' ||
    string_agg(day.teaching_day::text || ':' || day.schedule_key, ',' order by day.teaching_day)) end
  from private.course_preparation_days(p_run) day where day.lecturer_id = p_lecturer;
$$;

-- One projection supplies the reviewed, effective delivery (including overrides)
-- to both readiness and its write path.
create function private.course_readiness_delivery(p_run uuid)
returns jsonb language sql stable set search_path = '' as $$
  select jsonb_build_object(
    'zone', run.time_zone, 'mode', run.delivery_type, 'venue', run.venue,
    'readiness_link', coalesce(settings.meeting_url, ''),
    'meeting_link', coalesce(link.url, ''),
    'company_platform', coalesce(link.company_platform, false),
    'ready', case
      when exists(select from private.training_course_delivery where course_run_id = run.id)
        then private.training_delivery_complete(run.id)
      when run.delivery_type = 'online' then coalesce(link.company_platform, false)
        or private.readiness_https_url(settings.meeting_url) or private.readiness_https_url(link.url)
        or private.readiness_https_url(run.venue)
      else length(trim(run.venue)) > 0
    end,
    'sessions', coalesce((
      select jsonb_agg(jsonb_build_array(session.session_id, session.config) order by session.session_id)
      from private.training_effective_delivery(run.id) session
    ), '[]'::jsonb)
  )
  from public.course_runs run
  left join private.course_readiness_settings settings on settings.course_run_id = run.id
  left join private.course_meeting_links link on link.course_run_id = run.id
  where run.id = p_run and run.archived_at is null;
$$;

create function private.set_course_access_prepared(p_run_id uuid, p_access_key text, p_prepared boolean)
returns uuid language plpgsql security definer set search_path = '' as $$
declare
  delivery jsonb;
  actual text;
begin
  -- Same ordering and current-assignment authority as material confirmations.
  perform 1 from public.profiles where id = auth.uid() and active for share;
  if not found or p_prepared is null then raise insufficient_privilege; end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(auth.uid()::text, 0));
  delivery := private.course_readiness_delivery(p_run_id);
  actual := private.course_lecturer_access_key(p_run_id, auth.uid(), delivery);
  if actual is null then raise insufficient_privilege; end if;
  if p_access_key is distinct from actual then
    raise exception 'Course access details changed' using errcode = 'PT409';
  end if;
  if p_prepared then
    insert into private.course_access_preparation(course_run_id, lecturer_id, access_key)
    values (p_run_id, auth.uid(), actual)
    on conflict (course_run_id, lecturer_id) do update
      set access_key = excluded.access_key, confirmed_at = clock_timestamp()
      where course_access_preparation.access_key is distinct from excluded.access_key;
  else
    delete from private.course_access_preparation
    where course_run_id = p_run_id and lecturer_id = auth.uid() and access_key = actual;
  end if;
  return p_run_id;
end;
$$;

create function public.set_course_access_prepared(p_run_id uuid, p_access_key text, p_prepared boolean)
returns uuid language sql security invoker set search_path = '' as $$
  select private.set_course_access_prepared(p_run_id, p_access_key, p_prepared);
$$;

revoke all on function private.course_readiness_staffing(uuid),
  private.course_lecturer_access_key(uuid, uuid, jsonb), private.course_readiness_delivery(uuid),
  private.set_course_access_prepared(uuid, text, boolean),
  public.set_course_access_prepared(uuid, text, boolean)
  from public, anon, authenticated, service_role;
grant execute on function private.set_course_access_prepared(uuid, text, boolean),
  public.set_course_access_prepared(uuid, text, boolean) to authenticated;

-- Preserve the existing versioned settings and retry contract. Store the staffing
-- signature from the same statement as the newly reviewed schedule.
create or replace function private.confirm_course_sessions(
  p_course_run_id uuid, p_expected_version integer, p_request_id uuid
) returns uuid language plpgsql security definer set search_path = '' as $$
declare
  cfg private.course_readiness_settings;
  payload jsonb;
  result uuid;
begin
  if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
  perform 1 from public.profiles where id = auth.uid() and active for share;
  if not found or not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
  perform 1 from public.course_runs where id = p_course_run_id and archived_at is null for share;
  if not found then raise insufficient_privilege; end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('course-readiness:' || p_course_run_id::text, 0));
  payload := jsonb_build_object('action', 'sessions_confirmed', 'run', p_course_run_id, 'version', p_expected_version);
  result := private.readiness_retry(p_request_id, payload);
  if result is not null then return result; end if;
  if not exists (select 1 from public.course_sessions where course_run_id = p_course_run_id) then
    raise exception 'Sessions required' using errcode = '22023';
  end if;
  insert into private.course_readiness_settings(course_run_id) values (p_course_run_id) on conflict do nothing;
  select * into cfg from private.course_readiness_settings where course_run_id = p_course_run_id for update;
  if cfg.version is distinct from p_expected_version then
    raise exception 'Preparation settings changed; reload' using errcode = 'PT409';
  end if;
  update private.course_readiness_settings settings set
    version = settings.version + 1,
    confirmed_schedule = private.readiness_schedule(p_course_run_id),
    confirmed_staffing = staffing.staffing_key,
    confirmed_by = auth.uid(), confirmed_at = clock_timestamp(), updated_at = clock_timestamp()
  from private.course_readiness_staffing(p_course_run_id) staffing
  where settings.course_run_id = p_course_run_id;
  return private.readiness_record(p_course_run_id, p_request_id, payload, p_course_run_id,
    'sessions_confirmed', jsonb_build_object('schedule', private.readiness_schedule(p_course_run_id)));
end;
$$;

CREATE OR REPLACE FUNCTION private.readiness_snapshot_for_start(p_run uuid, p_background boolean)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
 r public.course_runs; cfg private.course_readiness_settings; checks jsonb; tasks jsonb; people jsonb;
 start_at timestamptz; finish_at timestamptz; deadline timestamptz; delivery_ok boolean; sessions_ok boolean;
 staffing record; contact jsonb; contact_ok boolean; access_details jsonb; access_ok boolean; access_checks jsonb;
 company_only boolean;
 instruction_ok boolean; assigned boolean;
 applicable integer; done integer; blocked boolean; state text; meeting text; management boolean; company_platform boolean; prepared_days jsonb;
begin
 select * into r from public.course_runs where id=p_run and archived_at is null;
 if not found then raise insufficient_privilege; end if;
 company_only := not p_background and not private.readiness_access(p_run);
 if company_only and not coalesce(private.client_has_organisation(r.organisation_id)
   and private.can_read_course_customer(r.id)
   and (r.published or exists(select from public.jobs job where job.course_run_id = r.id
     and job.status in ('published', 'filled'))), false) then
   raise exception 'Course preparation access denied' using errcode='42501';
 end if;
 select * into cfg from private.course_readiness_settings where course_run_id=p_run;
 if not found then
  cfg.course_run_id=p_run;cfg.version=0;cfg.materials_required=true;cfg.customer_required=true;cfg.contact_required=true;
  cfg.agreement_required=true;cfg.instructions_required=false;cfg.instructions='';cfg.instruction_version=1;cfg.meeting_url='';
 end if;
 management=private.has_permission('courses.manage');
 select min(starts_at),max(ends_at) into start_at,finish_at from public.course_sessions where course_run_id=r.id;

 company_platform=exists(select from private.course_meeting_links link
   where link.course_run_id=r.id and link.company_platform);
 meeting=case when company_platform then '' when private.readiness_https_url(cfg.meeting_url) then cfg.meeting_url
    when exists(select 1 from private.course_meeting_links link where link.course_run_id=r.id
      and private.readiness_https_url(link.url))
      then (select link.url from private.course_meeting_links link where link.course_run_id=r.id)
    when private.readiness_https_url(r.venue) then r.venue else '' end;
 access_details := private.course_readiness_delivery(r.id);
 delivery_ok := (access_details->>'ready')::boolean;
 deadline := least(cfg.preparation_deadline, start_at - interval '24 hours');
 contact := private.course_job_contact(r.id);
 contact_ok := coalesce(length(trim(contact->>'name')) > 0 and
   (nullif(trim(contact->>'email'), '') is not null or nullif(trim(contact->>'phone'), '') is not null), false);
 -- The exact company sees only its two operational obligations. In
 -- particular, no internal tasks, names, private notes or file references
 -- enter the response, even if they exist for this course.
 if company_only then
   done := delivery_ok::integer + contact_ok::integer;
   return jsonb_build_object(
     'id', r.id, 'title', (select title from public.course_templates where id = r.template_id),
     'organisation_name', (select name from public.organisations where id = r.organisation_id),
     'time_zone', r.time_zone, 'delivery_type', r.delivery_type, 'venue', '', 'meeting_url', '',
     'starts_at', start_at, 'ends_at', finish_at, 'as_of', now(), 'effective_deadline', deadline,
     'status', case when done = 2 and finish_at <= now() then 'completed'
       when done = 2 then 'ready' when deadline <= now() then 'blocked' else 'attention_required' end,
     'percentage', 50 * done, 'applicable_count', 2, 'completed_count', done,
     'can_manage', false, 'can_acknowledge', false, 'company_preparation', true,
     'settings', jsonb_build_object('version', 0, 'materials_required', false,
       'customer_required', false, 'contact_required', true, 'agreement_required', false,
       'instructions_required', false, 'instructions', '', 'instruction_version', 1,
       'meeting_url', '', 'preparation_deadline', null, 'sessions_confirmed', false),
     'checks', jsonb_build_array(
       jsonb_build_object('code','delivery','applicable',true,'complete',delivery_ok,'blocking',false,
         'responsible','company','href','/courses/'||r.id||'/workspace#course-overview'),
       jsonb_build_object('code','contact','applicable',true,'complete',contact_ok,'blocking',false,
         'responsible','company','href','/client')
     ),
     'tasks', '[]'::jsonb, 'lecturers', '[]'::jsonb, 'responsible_people', '[]'::jsonb,
     'documents', '[]'::jsonb, 'jobs', '[]'::jsonb);
 end if;
 select * into staffing from private.course_readiness_staffing(r.id);
 sessions_ok := staffing.complete and cfg.confirmed_schedule = private.readiness_schedule(r.id)
   and cfg.confirmed_staffing = staffing.staffing_key;
 select count(*) > 0, coalesce(bool_and(receipt.schedule_key is not distinct from day.schedule_key),false),
   coalesce(jsonb_agg(jsonb_build_object('lecturer_id',day.lecturer_id,'display_name',lecturer.display_name,
     'day',day.teaching_day,'schedule_key',day.schedule_key,
     'prepared',receipt.schedule_key is not distinct from day.schedule_key)
     order by day.teaching_day, lecturer.display_name, day.lecturer_id)
     filter (where not p_background and (management or day.lecturer_id=auth.uid())), '[]'::jsonb)
 into assigned, instruction_ok, prepared_days
 from private.course_preparation_days(r.id) day
 join public.profiles lecturer on lecturer.id=day.lecturer_id
 left join private.course_prepared_days receipt on receipt.course_run_id=r.id
   and receipt.lecturer_id=day.lecturer_id and receipt.teaching_day=day.teaching_day;
 select coalesce(bool_and(receipt.access_key = review.access_key and receipt.access_key is not null), false),
   coalesce(jsonb_agg(jsonb_build_object('id', lecturer.id, 'display_name', lecturer.display_name,
     'access_key', review.access_key, 'prepared', coalesce(receipt.access_key = review.access_key, false))
     order by lecturer.display_name, lecturer.id)
     filter (where not p_background and (management or lecturer.id = auth.uid())), '[]'::jsonb)
 into access_ok, access_checks
 from (select distinct lecturer_id from private.course_preparation_days(r.id)) assigned_lecturer
 join public.profiles lecturer on lecturer.id = assigned_lecturer.lecturer_id
 cross join lateral (select private.course_lecturer_access_key(r.id, lecturer.id, access_details) as access_key) review
 left join private.course_access_preparation receipt on receipt.course_run_id = r.id and receipt.lecturer_id = lecturer.id;
 -- A practical start checklist; agreement, qualification and accounting remain
 -- in their owning domains, independently of these operational tasks.
 checks := jsonb_build_array(
  jsonb_build_object('code','delivery','applicable',true,'complete',delivery_ok,'blocking',true,
    'responsible',case when r.organisation_id is not null then 'company' else 'management' end,
    'href',case when management then '/courses?editRun='||r.id||'&focus=delivery' end),
  jsonb_build_object('code','instructions','applicable',assigned,'complete',instruction_ok,'blocking',false,
    'responsible','lecturer','href',null),
  jsonb_build_object('code','sessions','applicable',true,'complete',coalesce(sessions_ok,false),'blocking',false,
    'responsible','management','href',case when management and not staffing.complete then '/courses?run='||r.id||'&focus=staffing' end),
  jsonb_build_object('code','contact','applicable',r.organisation_id is not null,'complete',contact_ok,'blocking',false,
    'responsible','company','href',case when management then '/courses/'||r.id||'/workspace#course-overview' end),
  jsonb_build_object('code','access','applicable',assigned,'complete',delivery_ok and access_ok,'blocking',false,
    'responsible','lecturer','href',null)
 );
 select count(*),count(*) filter(where (item->>'complete')::boolean),coalesce(bool_or((item->>'blocking')::boolean and not (item->>'complete')::boolean),false)
 into applicable,done,blocked from jsonb_array_elements(checks) item where (item->>'applicable')::boolean;
 blocked=blocked or (done<applicable and coalesce(deadline<=now(),false));
 state=case when done=applicable and finish_at<=now() then 'completed' when done=applicable then 'ready' when blocked then 'blocked' else 'attention_required' end;
 select coalesce(jsonb_agg(jsonb_build_object('id',task.id,'title',task.title,'required',task.required,
  'responsible_user_id',task.responsible_user_id,'responsible_name',p.display_name,'due_at',task.due_at,
  'completed_at',task.completed_at,'version',task.version,'can_complete',management or task.responsible_user_id=auth.uid()) order by task.due_at nulls last,task.created_at,task.id),'[]'::jsonb)
 into tasks from private.course_readiness_tasks task join public.profiles p on p.id=task.responsible_user_id
 where task.course_run_id=r.id and task.archived_at is null;
 select coalesce(jsonb_agg(jsonb_build_object('id',p.id,'display_name',p.display_name,'acknowledged',exists(
  select 1 from private.course_instruction_receipts a where a.course_run_id=r.id and a.instruction_version=cfg.instruction_version and a.user_id=p.id)) order by p.display_name,p.id),'[]'::jsonb)
 into people from public.profiles p where p.id in(select c.lecturer_id from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id=r.id and c.status='confirmed');
 return jsonb_build_object('id',r.id,'title',(select title from public.course_templates where id=r.template_id),
  'organisation_name',case when private.can_read_course_customer(r.id) then (select name from public.organisations where id=r.organisation_id) end,'time_zone',r.time_zone,
  'delivery_type',r.delivery_type,'venue',case when r.delivery_type='onsite' and private.can_read_course_customer(r.id) then r.venue else '' end,'meeting_url',case when private.can_read_course_customer(r.id) then meeting else '' end,
  'starts_at',start_at,'ends_at',finish_at,'status',state,'percentage',round(100.0*done/greatest(applicable,1)),
  'applicable_count',applicable,'completed_count',done,'can_manage',management,
  'can_acknowledge',exists(select 1 from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id=r.id and c.status='confirmed' and c.lecturer_id=auth.uid()),
  'settings',jsonb_build_object('version',cfg.version,'materials_required',cfg.materials_required,'customer_required',cfg.customer_required,
   'contact_required',cfg.contact_required,'agreement_required',cfg.agreement_required,'instructions_required',cfg.instructions_required,
   'instructions',cfg.instructions,'instruction_version',cfg.instruction_version,'meeting_url',case when private.can_read_course_customer(r.id) and not company_platform then cfg.meeting_url else '' end,
   'preparation_deadline',cfg.preparation_deadline,'sessions_confirmed',coalesce(sessions_ok,false)),
  'prepared_days',prepared_days,'company_platform',company_platform,
  'effective_deadline',deadline,'staffed',staffing.complete,'access_checks',access_checks,
  'checks',checks,'tasks',tasks,'lecturers',people,
  'responsible_people',case when management then people||jsonb_build_array(jsonb_build_object('id',auth.uid(),'display_name',(select display_name from public.profiles where id=auth.uid()))) else '[]'::jsonb end,
  'documents',coalesce((with course_documents as materialized (
    select d.id,d.original_name,d.created_at,j.id as job_id
    from public.jobs j
    cross join lateral private.readiness_job_document_ids(j.id) candidate
    join public.documents d on d.id=candidate.document_id
    join public.document_versions version on version.id=d.current_version_id
      and version.status='clean' and version.sha256 is not null
    where j.course_run_id=r.id and d.deleted_at is null and d.status='clean'
   )
   select jsonb_agg(jsonb_build_object('id',d.id,'name',d.original_name,'job_id',d.job_id) order by d.created_at desc,d.id)
   from course_documents d where private.can_access_document(d.id)),'[]'::jsonb),
  'jobs',coalesce((select jsonb_agg(jsonb_build_object('id',j.id,'title',j.title) order by j.created_at,j.id) from public.jobs j where j.course_run_id=r.id and private.can_read_job(j.id)),'[]'::jsonb),
  'as_of',now());
end;$function$;

-- The reviewed course deletion plan includes the exact new receipt rows.
-- Writes also obey the same fence as the other readiness ledgers.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.deletion_course_owned_relations()'::regprocedure);
  marker constant text := '(''private.course_prepared_days'', ''course_run_id'', ''public.course_runs''),';
begin
  if cardinality(string_to_array(definition, marker)) <> 2 then
    raise exception 'Expected the course-owned preparation deletion registry';
  end if;
  execute replace(definition, marker,
    marker || '(''private.course_access_preparation'', ''course_run_id'', ''public.course_runs''),');
end;
$migration$;

create trigger permanent_deletion_fence
before insert or update or delete on private.course_access_preparation
for each row execute function private.guard_permanent_deletion();

notify pgrst, 'reload schema';
commit;
