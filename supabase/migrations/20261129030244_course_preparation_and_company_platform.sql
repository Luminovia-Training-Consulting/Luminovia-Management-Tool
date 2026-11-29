begin;

alter table private.course_meeting_links
  add column company_platform boolean not null default false;

-- One acknowledgement per lecturer and local teaching day. The fingerprint
-- binds it to the actual intervals so an amended or reassigned date needs a new confirmation.
create table private.course_prepared_days (
  course_run_id uuid not null references public.course_runs(id) on delete cascade,
  lecturer_id uuid not null references public.profiles(id) on delete cascade,
  teaching_day date not null,
  schedule_key text not null,
  prepared_at timestamptz not null default clock_timestamp(),
  primary key(course_run_id, lecturer_id, teaching_day)
);
alter table private.course_prepared_days enable row level security;
revoke all on private.course_prepared_days from public, anon, authenticated, service_role;

create function private.course_preparation_days(p_run uuid)
returns table(lecturer_id uuid, teaching_day date, schedule_key text)
language sql stable set search_path = '' as $$
  select claim.lecturer_id, day.local_day::date,
    md5(string_agg(slot.id::text || ':' || extract(epoch from slot.starts_at)::text
      || ':' || extract(epoch from slot.ends_at)::text, ',' order by slot.id))
  from public.course_runs run
  join public.jobs job on job.course_run_id = run.id and job.status <> 'archived'
  join public.job_claims claim on claim.job_id = job.id and claim.status = 'confirmed'
  join public.profiles lecturer on lecturer.id = claim.lecturer_id and lecturer.active
  join public.assignment_sessions slot on slot.claim_id = claim.id and slot.released_at is null
  cross join lateral generate_series(
    date_trunc('day', slot.starts_at at time zone run.time_zone),
    date_trunc('day', (slot.ends_at - interval '1 microsecond') at time zone run.time_zone),
    interval '1 day'
  ) day(local_day)
  where run.id = p_run
  group by claim.lecturer_id, day.local_day;
$$;

create function private.mark_course_day_prepared(p_run_id uuid, p_day date, p_schedule_key text)
returns date language plpgsql security definer set search_path = '' as $$
declare actual text;
begin
  if not private.actor_active() or not private.lecturer_actor() then raise insufficient_privilege; end if;
  perform 1 from public.profiles where id=auth.uid() and active for share;
  if not found or not private.lecturer_actor() then raise insufficient_privilege; end if;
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

create function public.mark_course_day_prepared(p_run_id uuid, p_day date, p_schedule_key text)
returns date language sql security invoker set search_path = '' as $$
  select private.mark_course_day_prepared(p_run_id,p_day,p_schedule_key);
$$;

-- Only administrators teaching personally receive this prerequisite exception.
-- Assignment capacity, terms, course access and overlapping times still apply.
create function private.takeover_admin_exempt(p_lecturer uuid)
returns boolean language sql stable set search_path = '' as $$
  select exists (
    select 1 from public.user_roles
    where user_id = p_lecturer and role in ('admin','owner')
  );
$$;

revoke all on function private.takeover_admin_exempt(uuid), private.course_preparation_days(uuid),
  private.mark_course_day_prepared(uuid,date,text), public.mark_course_day_prepared(uuid,date,text)
  from public, anon, authenticated, service_role;
grant execute on function private.mark_course_day_prepared(uuid,date,text),
  public.mark_course_day_prepared(uuid,date,text) to authenticated;

CREATE OR REPLACE FUNCTION private.claim_job_base(p_job_id uuid, p_idempotency_key uuid, p_terms_version integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
 actor uuid:=auth.uid(); j public.jobs; c public.job_claims; v_contract uuid; takeover_status text; v_claim uuid; v_room uuid;
begin
 if not private.actor_active() then raise exception 'Authentication required' using errcode='42501'; end if;
 perform 1 from public.profiles where id=actor and active for share;
 if not found then raise exception 'Authentication required' using errcode='42501';end if;
 if p_idempotency_key is null or p_terms_version is null then raise exception 'Missing claim data' using errcode='22023'; end if;
 if not private.lecturer_actor() then return jsonb_build_object('status','not_eligible'); end if;
 -- Serialize requests per actor BEFORE per-job locking, protecting across distinct jobs and
 -- idempotency keys. Exclusion constraints provide a second independent conflict guard.
 perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(actor::text,0));
 select * into c from public.job_claims where lecturer_id=actor and idempotency_key=p_idempotency_key;
 if found then
  if c.job_id<>p_job_id then return jsonb_build_object('status','idempotency_conflict'); end if;
  return jsonb_build_object('status',c.status,'claim_id',c.id);
 end if;
 select * into j from public.jobs where id=p_job_id for update;
 if not found then return jsonb_build_object('status','unavailable'); end if;
 if j.status='filled' or (select count(*) from public.job_claims where job_id=j.id and status='confirmed')>=j.capacity then return jsonb_build_object('status','filled'); end if;
 if exists(select 1 from public.job_claims where job_id=j.id and lecturer_id=actor and status='confirmed') then return jsonb_build_object('status','already_assigned');end if;
 if j.status<>'published' or (j.claim_deadline is not null and j.claim_deadline<=now()) then return jsonb_build_object('status','unavailable'); end if;
 if j.terms_version<>p_terms_version then return jsonb_build_object('status','terms_changed'); end if;
 if not exists(select 1 from public.job_sessions where job_id=j.id) or exists(select 1 from public.job_sessions where job_id=j.id and starts_at<=now()) then return jsonb_build_object('status','unavailable'); end if;

 if not private.takeover_admin_exempt(actor) then
  perform private.lock_verified_job_topics(j.id, actor);
  if (j.urgent_reopened_at is not null and not private.job_required_profile_matches(j.id, actor))
     or (j.urgent_reopened_at is null and not private.job_subject_matches(j.id, actor)) then return jsonb_build_object('status','not_eligible'); end if;
 select gate.status, gate.contract_id into takeover_status, v_contract
 from private.takeover_requirements(j.id, actor,
   (select min(starts_at) from public.job_sessions where job_id=j.id),
   (select max(ends_at) from public.job_sessions where job_id=j.id)) gate;
 if takeover_status <> 'eligible' then return jsonb_build_object('status',takeover_status); end if;
 end if;
 if exists(select 1 from public.job_sessions js join public.assignment_sessions a on a.lecturer_id=actor and a.released_at is null and tstzrange(a.starts_at,a.ends_at,'[)') && tstzrange(js.starts_at,js.ends_at,'[)') where js.job_id=j.id)
 or exists(select 1 from public.job_sessions js join public.personal_events e on e.user_id=actor and tstzrange(e.starts_at,e.ends_at,'[)') && tstzrange(js.starts_at,js.ends_at,'[)') where js.job_id=j.id)
 then return jsonb_build_object('status','conflict'); end if;
 insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version,contract_id)
 values(j.id,actor,p_idempotency_key,j.amount,j.currency,j.rate_unit,j.total_amount,j.terms,j.terms_version,v_contract) returning id into v_claim;
 insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at) select v_claim,actor,starts_at,ends_at from public.job_sessions where job_id=j.id;
 update public.jobs set status=case when (select count(*) from public.job_claims where job_id=j.id and status='confirmed')>=j.capacity then 'filled' else 'published' end where id=j.id;
 insert into public.claim_events(claim_id,actor_id,event_type) values(v_claim,actor,'confirmed');
 insert into public.notifications(user_id,kind,resource_id) values(actor,'claim_confirmed',v_claim);
 insert into public.chat_rooms(job_id) values(j.id) on conflict(job_id) do update set job_id=excluded.job_id returning id into v_room;
 insert into public.chat_members(room_id,user_id) values(v_room,actor) on conflict(room_id,user_id) do update set removed_at=null,joined_at=clock_timestamp();
 update public.chat_rooms set owner_id=actor where id=v_room and owner_id is null;
 -- Claiming already holds the actor and job locks. Lock the run before the
 -- channel, matching enrolment, channel creation and assignment release.
 perform 1 from public.course_runs r
 where r.id = j.course_run_id and r.archived_at is null for no key update;
 if found then
  select r.id into v_room from public.chat_rooms r
  where r.course_run_id = j.course_run_id and r.kind = 'participant_course' for update;
  if found then
   perform private.participant_chat_assignment_grant(v_room, actor);
   insert into public.chat_members(room_id,user_id) values(v_room,actor)
   on conflict(room_id,user_id) do update
   set removed_at=null,joined_at=clock_timestamp()
   where public.chat_members.removed_at is not null;
  end if;
 end if;
 return jsonb_build_object('status','confirmed','claim_id',v_claim);
exception when exclusion_violation then
 -- PL/pgSQL exception subtransaction rolls back EVERY preceding write.
 return jsonb_build_object('status','conflict');
end;$function$;

CREATE OR REPLACE FUNCTION private.set_course_meeting_link(p_run_id uuid, p_url text, p_expected_version integer, p_company_platform boolean)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
  context jsonb;
  authority text;
  port text;
  link private.course_meeting_links%rowtype;
  current_version integer;
begin
  context := private.course_workspace_context(p_run_id);
  if not (coalesce((context->>'staff')::boolean, false) or coalesce((context->>'client')::boolean, false)) then
    raise exception 'Course meeting link editor required' using errcode = '42501';
  end if;
  if (select edition from private.installation_identity) = 'internal' then
    perform private.lock_course_premium(p_run_id);
  else
    -- Take the same licence and course locks as instructor release. Recheck
    -- the actor below if the assignment or course changes while we wait.
    perform private.lock_academy_course_access();
    perform 1 from public.course_runs run
    join public.organisations org on org.id = run.organisation_id
    where run.id = p_run_id and run.archived_at is null and org.archived_at is null
    for no key update of run for share of org;
    if not found then raise insufficient_privilege; end if;
  end if;
  context := private.course_workspace_context(p_run_id);
  if not (coalesce((context->>'staff')::boolean, false) or coalesce((context->>'client')::boolean, false)) or

    (context->>'lms_enabled')::boolean is not true
    or not private.can_read_course_customer(p_run_id)
    or not exists (

       select 1 from public.course_runs run
       where run.id = p_run_id and run.archived_at is null and run.delivery_type = 'online'
         and coalesce((
           select max(session.ends_at) >= now()
           from public.course_sessions session where session.course_run_id = run.id
         ), true)
     ) then
    raise exception 'Course meeting link unavailable' using errcode = '42501';
  end if;
  if p_expected_version is null or p_expected_version < 0 then
    raise exception 'Invalid course meeting link version' using errcode = '22023';
  end if;
  if p_company_platform is null or (p_company_platform and p_url is not null) then raise invalid_parameter_value; end if;
  if p_company_platform and (select edition from private.installation_identity) <> 'internal' then
    raise insufficient_privilege;
  end if;
  if p_url is not null then
    -- Use the same printable ASCII HTTPS DNS-host grammar as the browser editor.
    -- Matching the authority separately also excludes embedded credentials.
    if char_length(p_url) > 2048 or p_url collate "C" !~ '^[!-~]+$' or
       strpos(p_url, chr(92)) > 0 then
      raise exception 'Invalid HTTPS course meeting link' using errcode = '22023';
    end if;
    authority := substring(p_url from '^https://([^/?#]+)');
    if authority is null or authority collate "C" !~
      '^([a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?[.])+[a-zA-Z]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(:[0-9]{1,5})?$'
      or char_length(split_part(authority, ':', 1)) > 253 then
      raise exception 'Invalid HTTPS course meeting link' using errcode = '22023';
    end if;
    port := nullif(split_part(authority, ':', 2), '');
    if port is not null and port::integer not between 1 and 65535 then
      raise exception 'Invalid HTTPS course meeting link' using errcode = '22023';
    end if;
  end if;
  select * into link from private.course_meeting_links where course_run_id = p_run_id;
  current_version := coalesce(link.version, 0);
  if current_version <> p_expected_version then
    raise exception 'Course meeting link changed' using errcode = 'PT409';
  end if;
  if link.url is distinct from p_url or coalesce(link.company_platform,false) <> p_company_platform then
    current_version := current_version + 1;
    insert into private.course_meeting_links(course_run_id, url, version, company_platform)
      values (p_run_id, p_url, current_version, p_company_platform)
      on conflict (course_run_id) do update set url = excluded.url, version = excluded.version, company_platform = excluded.company_platform;
    insert into public.audit_events(actor_id, action, resource_id, details)
      values (auth.uid(), 'course.meeting_link.updated', p_run_id,
              jsonb_build_object('version', current_version, 'configured', p_url is not null or p_company_platform)
              || case when p_company_platform then '{"company_platform":true}'::jsonb else '{}'::jsonb end);
  end if;
  return jsonb_build_object('url', p_url, 'version', current_version, 'can_edit', true)
    || case when p_company_platform then '{"company_platform":true}'::jsonb else '{}'::jsonb end;
end;
$function$;

CREATE OR REPLACE FUNCTION private.course_workspace_with_meeting_link(p_run_id uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
  workspace jsonb := private.course_workspace(p_run_id);
  link private.course_meeting_links%rowtype;
begin

    if (workspace->>'lms_enabled')::boolean is not true

    or workspace->>'delivery_type' <> 'online' or (workspace->>'ended')::boolean
    or not private.can_read_course_customer(p_run_id) then


    return workspace || jsonb_build_object('meeting_link', null);
  end if;
  select * into link from private.course_meeting_links where course_run_id = p_run_id;
  return workspace
    || case when link.company_platform then jsonb_build_object('venue','') else '{}'::jsonb end
    || jsonb_build_object(
    'meeting_link', jsonb_build_object(
      'url', link.url, 'version', coalesce(link.version, 0),
      'can_edit', ((workspace#>>'{access,staff}')::boolean or (workspace#>>'{access,client}')::boolean) and (
        (select edition from private.installation_identity) = 'internal'
        or coalesce(private.academy_course_access_status() = 'active', false)
      )
    ) || case when link.company_platform then '{"company_platform":true}'::jsonb else '{}'::jsonb end
  );
end;
$function$;

CREATE OR REPLACE FUNCTION private.training_effective_delivery(p_run uuid)
 RETURNS TABLE(session_id uuid, starts_at timestamp with time zone, ends_at timestamp with time zone, config jsonb, overridden boolean)
 LANGUAGE sql
 STABLE
 SET search_path TO ''
AS $function$
  select session.id,session.starts_at,session.ends_at,
    case when platform.company_platform then
      (current.config - array['meeting_url','meeting_id','meeting_access']) || '{"meeting_platform":"company"}'::jsonb
    else current.config end,
    delivery.overrides_enabled and override.course_session_id is not null
  from public.course_sessions session
  join private.training_course_delivery delivery on delivery.course_run_id=session.course_run_id
  left join private.training_session_delivery override on override.course_session_id=session.id
  left join private.course_meeting_links platform
    on platform.course_run_id = session.course_run_id
  cross join lateral (select delivery.defaults || case when delivery.overrides_enabled
    then coalesce(override.config,'{}'::jsonb) else '{}'::jsonb end as config) current
  where session.course_run_id=p_run
$function$;

CREATE OR REPLACE FUNCTION private.training_delivery_complete(p_run uuid)
 RETURNS boolean
 LANGUAGE sql
 STABLE
 SET search_path TO ''
AS $function$
  select not exists (
    select 1 from private.training_effective_delivery(p_run) session
    where (session.config->>'mode' in ('onsite','hybrid') and
      jsonb_typeof(session.config->'venue') is distinct from 'object')
      or (session.config->>'mode' in ('online','hybrid') and
        session.config->>'meeting_platform' is distinct from 'company' and
        not private.readiness_https_url(coalesce(session.config->>'meeting_url','')))
  )
$function$;

CREATE OR REPLACE FUNCTION private.readiness_snapshot_for_start(p_run uuid, p_background boolean)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
declare
 r public.course_runs; cfg private.course_readiness_settings; checks jsonb; tasks jsonb; people jsonb;
 start_at timestamptz; finish_at timestamptz; assignment_ok boolean; agreement_ok boolean; qualification_ok boolean;
 material_ok boolean; customer_ok boolean; contact_ok boolean; delivery_ok boolean; sessions_ok boolean;
 instruction_ok boolean; task_ok boolean; qualification_required boolean; agreement_required boolean;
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

 -- All scheduled sessions and every offered position must have a live, active
 -- lecturer allocation matching the source interval. Partial blocks never pass.
 assignment_ok=start_at is not null and not exists(
  select 1 from public.course_sessions s where s.course_run_id=r.id and not exists(
   select 1 from public.job_sessions js join public.jobs j on j.id=js.job_id
   where j.course_run_id=r.id and j.status<>'archived' and js.course_session_id=s.id
   and js.starts_at=s.starts_at and js.ends_at=s.ends_at and
   (select count(*) from public.job_claims c join public.profiles p on p.id=c.lecturer_id
    where c.job_id=j.id and c.status='confirmed' and p.active and private.lecturer_user(p.id)
    and exists(select 1 from public.assignment_sessions a where a.claim_id=c.id and a.released_at is null
     and a.starts_at=s.starts_at and a.ends_at=s.ends_at))>=j.capacity
  )
 ) and not exists(select 1 from public.jobs j where j.course_run_id=r.id and j.status<>'archived' and (
  not exists(select 1 from public.job_sessions js where js.job_id=j.id)
  or (select count(*) from public.job_claims c join public.profiles p on p.id=c.lecturer_id
    where c.job_id=j.id and c.status='confirmed' and p.active and private.lecturer_user(p.id))<j.capacity
  or exists(select 1 from public.job_sessions js where js.job_id=j.id and not exists(
   select 1 from public.course_sessions s where s.id=js.course_session_id and s.course_run_id=r.id and s.starts_at=js.starts_at and s.ends_at=js.ends_at))
 ));

 -- Prerequisite waivers for staff follow the actual assigned lecturer. Company
 -- contracts are evaluated for the course company without exposing files.
 agreement_required=(not assignment_ok and cfg.agreement_required) or exists (
  select from public.jobs job join public.job_claims claim on claim.job_id=job.id and claim.status='confirmed'
  where job.course_run_id=r.id and job.status<>'archived' and not private.takeover_admin_exempt(claim.lecturer_id)
    and (cfg.agreement_required or job.requires_contract or private.takeover_company(job.id,claim.lecturer_id) is not null)
 );
 agreement_ok=assignment_ok and not exists (
  select from public.jobs job join public.job_claims claim on claim.job_id=job.id and claim.status='confirmed'
  cross join lateral (select private.takeover_company(job.id, claim.lecturer_id) as id) company
  where job.course_run_id=r.id and job.status<>'archived' and not private.takeover_admin_exempt(claim.lecturer_id)
    and (cfg.agreement_required or job.requires_contract or company.id is not null)
    and case when company.id is not null then not exists (
      select from private.ready_organisation_contracts contract
      join public.organisations organisation on organisation.id=contract.organisation_id and organisation.archived_at is null
      where contract.organisation_id=company.id)
    else private.current_contract_for_interval(claim.lecturer_id,
      (select min(starts_at) from public.job_sessions where job_id=job.id),
      (select max(ends_at) from public.job_sessions where job_id=job.id)) is null end
 );
 qualification_required=exists (
  select from public.jobs job join public.job_claims claim on claim.job_id=job.id and claim.status='confirmed'
  where job.course_run_id=r.id and job.status<>'archived' and not private.takeover_admin_exempt(claim.lecturer_id)
    and (exists(select from public.job_requirements where job_id=job.id)
      or exists(select from public.course_template_topics where template_id=r.template_id))
 );
 qualification_ok=assignment_ok and not exists (
  select from public.job_claims claim join public.jobs job on job.id=claim.job_id
  where job.course_run_id=r.id and job.status<>'archived' and claim.status='confirmed'
    and not private.takeover_admin_exempt(claim.lecturer_id)
    and (not private.takeover_topics_selected(job.id, claim.lecturer_id)
      or not private.job_required_profile_matches(job.id, claim.lecturer_id))
 );
 material_ok=assignment_ok and not exists(select 1 from public.job_claims c join public.jobs j on j.id=c.job_id
  where j.course_run_id=r.id and c.status='confirmed' and not exists(select 1 from private.readiness_job_document_ids(j.id) candidate
   where private.readiness_material_access(candidate.document_id,c.lecturer_id,j.id)));
 customer_ok=exists(select 1 from public.organisations o where o.id=r.organisation_id and o.archived_at is null and length(trim(o.name))>0);
 contact_ok=customer_ok and exists(select 1 from public.organisation_contacts c where c.organisation_id=r.organisation_id
  and c.archived_at is null and length(trim(c.name))>0 and (length(trim(c.email))>0 or length(trim(c.phone))>0));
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
 select coalesce(bool_and(receipt.schedule_key is not distinct from day.schedule_key),false),
   coalesce(jsonb_agg(jsonb_build_object('lecturer_id',day.lecturer_id,'display_name',lecturer.display_name,
     'day',day.teaching_day,'schedule_key',day.schedule_key,
     'prepared',receipt.schedule_key is not distinct from day.schedule_key)
     order by day.teaching_day, lecturer.display_name, day.lecturer_id)
     filter (where not p_background and (management or day.lecturer_id=auth.uid())), '[]'::jsonb)
 into instruction_ok, prepared_days
 from private.course_preparation_days(r.id) day
 join public.profiles lecturer on lecturer.id=day.lecturer_id
 left join private.course_prepared_days receipt on receipt.course_run_id=r.id
   and receipt.lecturer_id=day.lecturer_id and receipt.teaching_day=day.teaching_day;
 task_ok=not exists(select 1 from private.course_readiness_tasks task where task.course_run_id=r.id and task.archived_at is null and task.required
  and (task.completed_at is null or not exists(select 1 from public.profiles p where p.id=task.responsible_user_id and p.active)));
 checks=jsonb_build_array(
  jsonb_build_object('code','lecturer','applicable',not assignment_ok,'complete',assignment_ok,'blocking',true,'responsible','management','href','/courses?run='||r.id),
  jsonb_build_object('code','agreement','applicable',agreement_required,'complete',coalesce(agreement_ok,false),'blocking',true,'responsible','management','href',case when management then '/contracts' else null end),
  jsonb_build_object('code','qualification','applicable',qualification_required,'complete',coalesce(qualification_ok,false),'blocking',false,'responsible','lecturer','href',case when management then '/admin/people' else '/profile' end),
  jsonb_build_object('code','materials','applicable',cfg.materials_required,'complete',coalesce(material_ok,false),'blocking',false,'responsible','management','href','/files'),
  jsonb_build_object('code','delivery','applicable',true,'complete',delivery_ok,'blocking',true,'responsible','management','href','/courses?run='||r.id),
  jsonb_build_object('code','customer','applicable',cfg.customer_required or cfg.contact_required,'complete',customer_ok,'blocking',true,'responsible','management','href',case when management then '/clients' else null end),
  jsonb_build_object('code','contact','applicable',cfg.contact_required,'complete',contact_ok,'blocking',false,'responsible','management','href',case when management then '/clients' else null end),
  jsonb_build_object('code','sessions','applicable',true,'complete',coalesce(sessions_ok,false),'blocking',true,'responsible','management','href','/calendar'),
  jsonb_build_object('code','instructions','applicable',start_at is not null,'complete',instruction_ok,'blocking',false,'responsible','lecturer','href',null),
  jsonb_build_object('code','tasks','applicable',exists(select 1 from private.course_readiness_tasks task where task.course_run_id=r.id and task.archived_at is null and task.required),'complete',task_ok,'blocking',false,'responsible','assignee','href',null)
 );
 select count(*),count(*) filter(where (item->>'complete')::boolean),coalesce(bool_or((item->>'blocking')::boolean and not (item->>'complete')::boolean),false)
 into applicable,done,blocked from jsonb_array_elements(checks) item where (item->>'applicable')::boolean;
 blocked=blocked or (done<applicable and (coalesce(cfg.preparation_deadline,start_at)<=now() or exists(
  select 1 from private.course_readiness_tasks task where task.course_run_id=r.id and task.archived_at is null and task.required and task.completed_at is null and task.due_at<=now())));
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
  'checks',checks,'tasks',tasks,'lecturers',people,
  'responsible_people',case when management then people||jsonb_build_array(jsonb_build_object('id',auth.uid(),'display_name',(select display_name from public.profiles where id=auth.uid()))) else '[]'::jsonb end,
  'documents',coalesce((with course_documents as materialized (
    select d.id,d.original_name,d.created_at,j.id as job_id
    from public.jobs j
    cross join lateral private.readiness_job_document_ids(j.id) candidate
    join public.documents d on d.id=candidate.document_id
    where j.course_run_id=r.id and d.deleted_at is null and d.status='clean'
   )
   select jsonb_agg(jsonb_build_object('id',d.id,'name',d.original_name,'job_id',d.job_id) order by d.created_at desc,d.id)
   from course_documents d where private.can_access_document(d.id)),'[]'::jsonb),
  'jobs',coalesce((select jsonb_agg(jsonb_build_object('id',j.id,'title',j.title) order by j.created_at,j.id) from public.jobs j where j.course_run_id=r.id and private.can_read_job(j.id)),'[]'::jsonb),
  'as_of',now());
end;$function$;


-- The original RPC keeps its request and response shape for link-only clients.
create or replace function private.set_course_meeting_link(p_run_id uuid,p_url text,p_expected_version integer)
returns jsonb language sql security definer set search_path = '' as $$
  select private.set_course_meeting_link(p_run_id,p_url,p_expected_version,false);
$$;

create function public.set_course_company_platform(p_run_id uuid,p_expected_version integer)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.set_course_meeting_link(p_run_id,null,p_expected_version,true);
$$;

revoke all on function private.set_course_meeting_link(uuid,text,integer,boolean),
  public.set_course_company_platform(uuid,integer) from public, anon, authenticated, service_role;
grant execute on function private.set_course_meeting_link(uuid,text,integer,boolean),
  public.set_course_company_platform(uuid,integer) to authenticated;

notify pgrst, 'reload schema';
commit;
