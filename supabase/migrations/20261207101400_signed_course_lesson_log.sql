begin;

-- A signed lesson entry is intended for company readers. Keep it separate
-- from the existing confidential delivery notes and finance evidence.
create table private.course_lesson_log_versions (
  session_id uuid not null references public.assignment_sessions(id),
  revision integer not null check (revision > 0),
  course_run_id uuid not null,
  organisation_id uuid,
  lecturer_id uuid not null,
  lecturer_name text not null,
  scheduled_start timestamptz not null,
  scheduled_end timestamptz not null,
  time_zone text not null,
  topic text not null check (length(topic) between 1 and 200),
  description text not null check (length(description) between 1 and 4000),
  signed_at timestamptz not null default clock_timestamp(),
  request_id uuid not null,
  primary key (session_id, revision),
  unique (lecturer_id, request_id)
);

alter table private.course_lesson_log_versions enable row level security;
revoke all on private.course_lesson_log_versions from public, anon, authenticated, service_role;
create trigger immutable_course_lesson_log
  before update or delete on private.course_lesson_log_versions
  for each row execute function private.immutable_delivery_evidence();

-- Snapshot the signer's displayed name and exact scheduled interval. Exclude
-- internal request keys and tenant/actor IDs from browser projections.
create function private.course_lesson_log_version_json(p_version private.course_lesson_log_versions)
returns jsonb language sql immutable set search_path = '' as $$
  select jsonb_build_object(
    'revision', p_version.revision,
    'lecturer_name', p_version.lecturer_name,
    'scheduled_start', p_version.scheduled_start,
    'scheduled_end', p_version.scheduled_end,
    'time_zone', p_version.time_zone,
    'topic', p_version.topic,
    'description', p_version.description,
    'signed_at', p_version.signed_at
  );
$$;

-- Choose one portfolio scope on list reads. A detail bookmark may use any
-- of the caller's current capabilities; the caller never supplies an actor.
create function private.course_lesson_log_item(p_session_id uuid, p_scope text, p_history boolean)
returns jsonb language sql stable set search_path = '' as $$
  select jsonb_build_object(
    'session_id', session.id,
    'course_run_id', run.id,
    'title', job.title,
    'lecturer_name', lecturer.display_name,
    'scheduled_start', session.starts_at,
    'scheduled_end', session.ends_at,
    'time_zone', job.time_zone,
    'can_sign', scope.own and current_session.can_sign,
    'expected_revision', case when scope.own and current_session.can_sign then coalesce((
      select max(entry.revision) from private.course_lesson_log_versions entry where entry.session_id = session.id
    ), 0) end,
    'signed', revisions.contents -> 0,
    'history', case when p_history then coalesce(revisions.contents - 0, '[]'::jsonb) else '[]'::jsonb end
  )
  from public.assignment_sessions session
  join public.job_claims claim on claim.id = session.claim_id
  join public.jobs job on job.id = claim.job_id
  join public.course_runs run on run.id = job.course_run_id
  join public.profiles lecturer on lecturer.id = claim.lecturer_id
  cross join lateral (select
    claim.lecturer_id = auth.uid() and private.lecturer_actor() and (p_scope is null or p_scope = 'own') as own,
    private.has_permission('courses.manage') and (p_scope is null or p_scope = 'management') as management,
    private.client_has_organisation(run.organisation_id) and (p_scope is null or p_scope = 'customer') as customer
  ) scope
  cross join lateral (select
    claim.status = 'confirmed' and session.released_at is null
      and session.ends_at <= statement_timestamp() and run.archived_at is null as can_sign
  ) current_session
  cross join lateral (
    select jsonb_agg(private.course_lesson_log_version_json(version) order by version.revision desc) as contents
    from (
      select * from private.course_lesson_log_versions entry
      where entry.session_id = session.id and entry.course_run_id = run.id
        and ((scope.own and entry.lecturer_id = auth.uid()) or scope.management
          or (scope.customer and entry.organisation_id = run.organisation_id))
      order by entry.revision desc
      limit (case when p_history then 25 else 1 end)
    ) version
  ) revisions
  where session.id = p_session_id and private.actor_active()
    and ((scope.own and current_session.can_sign)
      or (revisions.contents is not null and (scope.own or scope.management or scope.customer)));
$$;

create function private.course_lesson_log_list(
  p_scope text, p_before_at timestamptz, p_before_id uuid, p_limit integer
)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  result jsonb;
  rows_count integer;
begin
  if p_scope is null or p_scope not in ('own','management','customer')
    or p_limit is null or p_limit not between 1 and 50
    or ((p_before_at is null) <> (p_before_id is null))
    or (p_before_at is not null and not isfinite(p_before_at)) then
    raise exception 'Invalid lesson log page' using errcode = '22023';
  end if;
  if not private.actor_active()
    or (p_scope = 'own' and not private.lecturer_actor())
    or (p_scope = 'management' and not private.has_permission('courses.manage'))
    or (p_scope = 'customer' and not private.has_role(array['client'])) then
    raise insufficient_privilege using message = 'Lesson log access required';
  end if;

  select coalesce(jsonb_agg(page.item order by page.starts_at desc,page.id desc),'[]'::jsonb), count(*)
  into result, rows_count
  from (
    select session.id, session.starts_at, projection.item
    from public.assignment_sessions session
    join public.job_claims claim on claim.id = session.claim_id
    join public.jobs job on job.id = claim.job_id
    join public.course_runs run on run.id = job.course_run_id
    cross join lateral (select private.course_lesson_log_item(session.id, p_scope, false) as item) projection
    where session.ends_at <= statement_timestamp()
      and (p_before_at is null or (session.starts_at,session.id) < (p_before_at,p_before_id))
      and ((p_scope = 'own' and claim.lecturer_id = auth.uid()) or p_scope = 'management'
        or (p_scope = 'customer' and private.client_has_organisation(run.organisation_id)))
      and projection.item is not null
    order by session.starts_at desc, session.id desc
    limit p_limit + 1
  ) page;
  return jsonb_build_object(
    'items', case when rows_count > p_limit then result - p_limit else result end,
    'has_more', rows_count > p_limit
  );
end;
$$;

create function private.course_lesson_log_detail(p_session_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare item jsonb := private.course_lesson_log_item(p_session_id, null, true);
begin
  if item is null then raise insufficient_privilege using message = 'Lesson log access required'; end if;
  return item;
end;
$$;

-- Follow the existing claim-before-assignment-session lock order. A lost
-- response can return its exact signed version only after authorization.
create function private.sign_course_lesson_log(
  p_session_id uuid, p_expected_revision integer, p_expected_start timestamptz,
  p_expected_end timestamptz, p_topic text, p_description text, p_request_id uuid
)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  account public.profiles%rowtype;
  claim public.job_claims%rowtype;
  session public.assignment_sessions%rowtype;
  run public.course_runs%rowtype;
  signature private.course_lesson_log_versions%rowtype;
  zone text;
  latest_revision integer;
  topic text := btrim(p_topic);
  description text := btrim(p_description);
begin
  if p_session_id is null or p_expected_revision is null or p_expected_revision < 0
    or p_expected_start is null or p_expected_end is null or p_request_id is null
    or topic is null or length(topic) not between 1 and 200
    or description is null or length(description) not between 1 and 4000 then
    raise exception 'Invalid lesson log entry' using errcode = '22023';
  end if;
  select * into account from public.profiles where id = auth.uid() and active for share;
  if not found or not private.lecturer_actor() then
    raise insufficient_privilege using message = 'Assigned lecturer required';
  end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(
    'course-lesson-log:' || auth.uid()::text || ':' || p_request_id::text, 0
  ));
  select * into claim from public.job_claims
  where id = (select claim_id from public.assignment_sessions where id = p_session_id)
  for update;
  select * into session from public.assignment_sessions where id = p_session_id for update;
  select course.* into run from public.jobs job
  join public.course_runs course on course.id = job.course_run_id
  where job.id = claim.job_id;
  if claim.id is null or session.id is null or session.claim_id <> claim.id
    or claim.lecturer_id <> auth.uid() or claim.status <> 'confirmed'
    or session.released_at is not null or run.id is null or run.archived_at is not null then
    raise insufficient_privilege using message = 'Current course allocation required';
  end if;

  select * into signature from private.course_lesson_log_versions
  where lecturer_id = auth.uid() and request_id = p_request_id;
  if found then
    if signature.session_id <> p_session_id
      or signature.course_run_id <> run.id
      or signature.organisation_id is distinct from run.organisation_id
      or signature.revision - 1 <> p_expected_revision
      or signature.scheduled_start <> p_expected_start or signature.scheduled_end <> p_expected_end
      or signature.topic <> topic or signature.description <> description then
      raise exception 'Lesson log request does not match signed entry' using errcode = '22023';
    end if;
    return private.course_lesson_log_version_json(signature);
  end if;

  select coalesce(max(revision), 0) into latest_revision
  from private.course_lesson_log_versions where session_id = p_session_id;
  if latest_revision <> p_expected_revision or session.starts_at <> p_expected_start
    or session.ends_at <> p_expected_end then
    raise exception 'course_lesson_log_changed' using errcode = 'PT409';
  end if;
  if session.ends_at > statement_timestamp() then
    raise exception 'The teaching session has not ended' using errcode = '22023';
  end if;

  select time_zone into zone from public.jobs where id = claim.job_id;
  insert into private.course_lesson_log_versions(
    session_id, revision, course_run_id, organisation_id, lecturer_id, lecturer_name,
    scheduled_start, scheduled_end, time_zone, topic, description, request_id
  ) values (
    session.id, latest_revision + 1, run.id, run.organisation_id, account.id, account.display_name,
    session.starts_at, session.ends_at, zone, topic, description, p_request_id
  ) returning * into signature;
  insert into public.audit_events(actor_id, action, resource_id, details)
  values (account.id, 'course_lesson_log.signed', session.id,
    jsonb_build_object('course_run_id', run.id, 'revision', signature.revision));

  return private.course_lesson_log_version_json(signature);
end;
$$;

create function public.course_lesson_log_list(
  p_scope text, p_before_at timestamptz default null, p_before_id uuid default null,
  p_limit integer default 25
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_lesson_log_list(p_scope, p_before_at, p_before_id, p_limit);
$$;

create function public.course_lesson_log_detail(p_session_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_lesson_log_detail(p_session_id);
$$;

create function public.sign_course_lesson_log(
  p_session_id uuid, p_expected_revision integer, p_expected_start timestamptz,
  p_expected_end timestamptz, p_topic text, p_description text, p_request_id uuid
)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.sign_course_lesson_log(p_session_id, p_expected_revision, p_expected_start,
    p_expected_end, p_topic, p_description, p_request_id);
$$;

revoke all on function private.course_lesson_log_version_json(private.course_lesson_log_versions),
  private.course_lesson_log_item(uuid,text,boolean),
  private.course_lesson_log_list(text,timestamptz,uuid,integer), private.course_lesson_log_detail(uuid),
  private.sign_course_lesson_log(uuid,integer,timestamptz,timestamptz,text,text,uuid),
  public.course_lesson_log_list(text,timestamptz,uuid,integer), public.course_lesson_log_detail(uuid),
  public.sign_course_lesson_log(uuid,integer,timestamptz,timestamptz,text,text,uuid)
from public, anon, authenticated, service_role;
grant execute on function
  private.course_lesson_log_list(text,timestamptz,uuid,integer), private.course_lesson_log_detail(uuid),
  private.sign_course_lesson_log(uuid,integer,timestamptz,timestamptz,text,text,uuid),
  public.course_lesson_log_list(text,timestamptz,uuid,integer), public.course_lesson_log_detail(uuid),
  public.sign_course_lesson_log(uuid,integer,timestamptz,timestamptz,text,text,uuid)
to authenticated;

-- Only retained records appear in the evidence archive. These changes do not
-- alter any submitted evidence, financial eligibility or downstream projections.
do $archive$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.delivery_can_read(uuid)'::regprocedure,
      'left join private.delivery_records d on d.session_id=s.id',
      'join private.delivery_records d on d.session_id=s.id'),
    ('private.delivery_sessions(text,timestamptz,uuid,integer)'::regprocedure,
      'left join private.delivery_records d on d.session_id=s.id',
      'join private.delivery_records d on d.session_id=s.id'),
    ('private.delivery_mutate(uuid,integer,text,jsonb,uuid)'::regprocedure,
      $old$ insert into private.delivery_records(session_id) values(s.id) on conflict do nothing;
 select * into d from private.delivery_records where session_id=s.id for update;$old$,
      $new$ select * into d from private.delivery_records where session_id=s.id for update;
 if not found then raise exception 'Retained delivery record required' using errcode='42501';end if;$new$)
  ) changes(signature, before_text, after_text)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition, patch.before_text)) <> 2 then
      raise exception 'Unexpected legacy delivery archive boundary in %', patch.signature;
    end if;
    execute replace(definition, patch.before_text, patch.after_text);
  end loop;
end;
$archive$;

notify pgrst, 'reload schema';
commit;
