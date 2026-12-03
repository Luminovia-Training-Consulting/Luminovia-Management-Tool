begin;

-- An exam confirmation belongs to the assigned lecturer and the reviewed
-- requirement version. Removing a course also removes its confirmations.
create table private.course_exam_preparation (
  run_id uuid not null references private.course_exam_settings(run_id) on delete cascade,
  lecturer_id uuid not null references public.profiles(id) on delete cascade,
  exam_version integer not null check (exam_version >= 0),
  prepared_at timestamptz not null default clock_timestamp(),
  primary key (run_id, lecturer_id)
);
create index course_exam_preparation_lecturer on private.course_exam_preparation(lecturer_id);
alter table private.course_exam_preparation enable row level security;
revoke all on private.course_exam_preparation from public, anon, authenticated, service_role;

create function private.mark_course_exam_prepared(p_run_id uuid, p_version integer)
returns integer language plpgsql security definer set search_path = '' as $$
declare current_version integer;
begin
  if not private.actor_active() then raise insufficient_privilege; end if;
  perform 1 from public.profiles where id=auth.uid() and active for share;
  if not found then raise insufficient_privilege; end if;
  -- Use the same actor lock as assignment and day confirmation writes.
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(auth.uid()::text,0));
  if not exists (
    select from private.course_preparation_days(p_run_id) where lecturer_id=auth.uid()
  ) or not exists (
    select from public.course_runs where id=p_run_id and archived_at is null
  ) then raise insufficient_privilege; end if;
  select setting.version into current_version
    from private.course_exam_settings setting where run_id=p_run_id and required for share;
  if not found or current_version is distinct from p_version then
    raise exception 'Exam requirement changed' using errcode='PT409';
  end if;
  insert into private.course_exam_preparation(run_id,lecturer_id,exam_version)
    values(p_run_id,auth.uid(),current_version)
    on conflict(run_id,lecturer_id) do update set
      exam_version=excluded.exam_version, prepared_at=clock_timestamp()
    where course_exam_preparation.exam_version<>excluded.exam_version;
  return current_version;
end;
$$;
create function public.mark_course_exam_prepared(p_run_id uuid, p_version integer)
returns integer language sql security invoker set search_path = '' as $$
  select private.mark_course_exam_prepared(p_run_id,p_version);
$$;
revoke all on function private.mark_course_exam_prepared(uuid,integer),
  public.mark_course_exam_prepared(uuid,integer) from public, anon, authenticated, service_role;
grant execute on function private.mark_course_exam_prepared(uuid,integer),
  public.mark_course_exam_prepared(uuid,integer) to authenticated;

-- A current teaching allocation is exact authority for personal preparation,
-- including administrators who have accepted the teaching work themselves.
create or replace function private.mark_course_day_prepared(p_run_id uuid, p_day date, p_schedule_key text)
returns date language plpgsql security definer set search_path = '' as $$
declare actual text;
begin
  if not private.actor_active() then raise insufficient_privilege; end if;
  perform 1 from public.profiles where id=auth.uid() and active for share;
  if not found then raise insufficient_privilege; end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(auth.uid()::text,0));
  select schedule_key into actual from private.course_preparation_days(p_run_id)
    where lecturer_id = auth.uid() and teaching_day = p_day;
  if not found then raise insufficient_privilege; end if;
  if p_schedule_key is distinct from actual then
    raise exception 'Teaching day changed' using errcode = 'PT409';
  end if;
  insert into private.course_prepared_days(course_run_id, lecturer_id, teaching_day, schedule_key)
    values(p_run_id, auth.uid(), p_day, actual)
    on conflict(course_run_id, lecturer_id, teaching_day) do update
    set schedule_key = excluded.schedule_key, prepared_at = clock_timestamp()
    where course_prepared_days.schedule_key <> excluded.schedule_key;
  return p_day;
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
 start_at timestamptz; finish_at timestamptz; delivery_ok boolean; sessions_ok boolean;
 instruction_ok boolean; assigned boolean; required_exam_version integer; exam_ok boolean; exam_lecturers jsonb;
 applicable integer; done integer; blocked boolean; state text; meeting text; management boolean; company_platform boolean; prepared_days jsonb;
begin
 if not p_background and not private.readiness_access(p_run) then raise exception 'Course preparation access denied' using errcode='42501';end if;
 select * into r from public.course_runs where id=p_run;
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
 delivery_ok=case when exists(select from private.training_course_delivery where course_run_id=r.id)
      then private.training_delivery_complete(r.id) else case r.delivery_type when 'online' then company_platform or meeting<>'' else length(trim(r.venue))>0 end end;
 sessions_ok=start_at is not null and cfg.confirmed_schedule=private.readiness_schedule(r.id);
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
 select setting.version into required_exam_version
 from private.course_exam_settings setting where setting.run_id=r.id and setting.required;
 if required_exam_version is not null then
  select coalesce(bool_and(receipt.exam_version=required_exam_version and receipt.exam_version is not null),false),
   coalesce(jsonb_agg(jsonb_build_object('id',lecturer.id,'display_name',lecturer.display_name,
     'prepared',coalesce(receipt.exam_version=required_exam_version,false)) order by lecturer.display_name,lecturer.id)
     filter (where not p_background and (management or lecturer.id=auth.uid())), '[]'::jsonb)
  into exam_ok, exam_lecturers
  from (select distinct lecturer_id from private.course_preparation_days(r.id)) assigned_lecturer
  join public.profiles lecturer on lecturer.id=assigned_lecturer.lecturer_id
  left join private.course_exam_preparation receipt on receipt.run_id=r.id and receipt.lecturer_id=lecturer.id;
 end if;
 -- Delivery belongs to the company where one is linked. Teaching confirmations
 -- describe only assigned work. Publication and claim rules own their prerequisites.
 checks=jsonb_build_array(
  jsonb_build_object('code','delivery','applicable',true,'complete',delivery_ok,'blocking',true,
    'responsible',case when r.organisation_id is not null then 'company' else 'management' end,'href','/courses?run='||r.id),
  jsonb_build_object('code','instructions','applicable',assigned,'complete',instruction_ok,'blocking',false,'responsible','lecturer','href',null),
  jsonb_build_object('code','exam','applicable',required_exam_version is not null,'complete',coalesce(exam_ok,false),'blocking',false,'responsible','lecturer','href',null)
 );
 select count(*),count(*) filter(where (item->>'complete')::boolean),coalesce(bool_or((item->>'blocking')::boolean and not (item->>'complete')::boolean),false)
 into applicable,done,blocked from jsonb_array_elements(checks) item where (item->>'applicable')::boolean;
 blocked=blocked or (done<applicable and coalesce(coalesce(cfg.preparation_deadline,start_at)<=now(),false));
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
  'exam_preparation',case when required_exam_version is not null then jsonb_build_object('version',required_exam_version,'lecturers',exam_lecturers) end,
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

create or replace function private.course_start_planning(p_course_run_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  managing boolean := private.has_permission('courses.manage');
  courses jsonb;
begin
  if not private.actor_active()
     or (p_course_run_id is null and not managing)
     or (p_course_run_id is not null and not private.readiness_access(p_course_run_id)) then
    raise insufficient_privilege;
  end if;
  with candidates as materialized (
    select run.id, first_session.starts_at
    from public.course_runs run
    cross join lateral (
      select min(session.starts_at) as starts_at
      from public.course_sessions session where session.course_run_id = run.id
    ) first_session
    where run.archived_at is null and (
      run.id = p_course_run_id
      or (p_course_run_id is null and first_session.starts_at
        between now() - interval '1 day' and now() + interval '7 days'
        and (run.published or exists (
          select 1 from public.jobs job where job.course_run_id = run.id
          and job.status in ('published', 'filled')
        )))
    )
    order by first_session.starts_at nulls last, run.id
    limit 100
  ), snapshots as materialized (
    select candidate.id, candidate.starts_at,
      private.readiness_snapshot(candidate.id) as readiness
    from candidates candidate
  )
  select coalesce(jsonb_agg(jsonb_build_object(
    'id', item.id, 'title', item.readiness->>'title',
    'starts_at', item.starts_at, 'time_zone', item.readiness->>'time_zone',
    'deadline', due.deadline,
    'status', case when item.starts_at is null then 'unscheduled'
                   when item.readiness->>'status' in ('ready','completed') then 'ready'
                   when due.deadline <= now() then 'overdue' else 'pending' end,
    'missing', (select coalesce(jsonb_agg(requirement->>'code'), '[]'::jsonb)
      from jsonb_array_elements(item.readiness->'checks') requirement
      where (requirement->>'applicable')::boolean and not (requirement->>'complete')::boolean),
    'responsible', coalesce(responsible.name, teachers.names),
    'backup', backup.name,
    'version', coalesce(policy.version, 0),
    'responsible_id', case when managing then responsible.id end,
    'backup_id', case when managing then backup.id end
  ) order by item.starts_at nulls last, item.id), '[]'::jsonb) into courses
  from snapshots item
  left join private.course_start_policies policy on policy.course_run_id = item.id
  left join private.course_readiness_settings prep on prep.course_run_id = item.id
  left join private.course_start_staff() responsible on responsible.id = policy.responsible_user_id
  left join private.course_start_staff() backup on backup.id = policy.backup_user_id
  left join lateral (
    -- Names were already scoped in the readiness snapshot from which we read.
    select string_agg(distinct person->>'display_name', ', ' order by person->>'display_name') as names
    from jsonb_array_elements(item.readiness->'prepared_days') person
  ) teachers on responsible.id is null
  cross join lateral (
    select least(prep.preparation_deadline, item.starts_at - interval '24 hours') as deadline
  ) due
  where p_course_run_id is not null or item.readiness->>'status' not in ('ready', 'completed');

  return jsonb_build_object('items', courses, 'can_manage', managing, 'staff',
    case when managing and p_course_run_id is not null then coalesce(
      (select jsonb_agg(to_jsonb(person) order by person.name, person.id)
       from private.course_start_staff() person), '[]'::jsonb) else '[]'::jsonb end);
end;
$$;

commit;
