begin;

-- Personal readiness follows current teaching authority. An Internal
-- administrator who personally accepted a marketplace offer can prepare it
-- without a lecturer role, under the same exception as the claim.
create function private.course_preparation_actor_eligible(p_user_id uuid)
returns boolean language sql stable set search_path = '' as $$
  select private.lecturer_user(p_user_id) or (
    private.takeover_admin_exempt(p_user_id)
    and (select edition from private.installation_identity) = 'internal'
    and exists (
      select 1 from public.profiles profile
      join public.user_roles account_role on account_role.user_id = profile.id
      join public.role_permissions permission on permission.role = account_role.role
      where profile.id = p_user_id and profile.active and permission.permission = 'jobs.manage'
    )
  );
$$;

revoke all on function private.course_preparation_actor_eligible(uuid)
  from public, anon, authenticated, service_role;

-- Preserve the existing UTC/ISO fingerprint for the same stored instants.
alter function private.readiness_schedule(uuid) set timezone to 'UTC';
alter function private.readiness_schedule(uuid) set datestyle to 'ISO, YMD';

do $migration$
declare
  target regprocedure;
  definition text;
  profile_anchor constant text := 'and lecturer.active';
  old_people constant text := $old$into people from public.profiles p where p.id in(select c.lecturer_id from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id=r.id and c.status='confirmed');$old$;
  old_acknowledge constant text := $old$'can_acknowledge',exists(select 1 from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id=r.id and c.status='confirmed' and c.lecturer_id=auth.uid()),$old$;
  old_instructions_actor constant text := $old$if not exists(select 1 from public.job_claims c join public.jobs j on j.id=c.job_id where j.course_run_id=p_course_run_id and c.status='confirmed' and c.lecturer_id=auth.uid()) then$old$;
begin
  foreach target in array array['private.course_readiness_staffing(uuid)'::regprocedure,
    'private.course_preparation_days(uuid)'::regprocedure] loop
    definition := pg_catalog.pg_get_functiondef(target);
    if cardinality(string_to_array(definition, profile_anchor)) <> 2 then
      raise exception 'Expected one preparation actor in %', target;
    end if;
    execute replace(definition, profile_anchor,
      'and private.course_preparation_actor_eligible(lecturer.id)');
  end loop;

  definition := pg_catalog.pg_get_functiondef('private.readiness_snapshot_for_start(uuid,boolean)'::regprocedure);
  if cardinality(string_to_array(definition, old_people)) <> 2
    or cardinality(string_to_array(definition, old_acknowledge)) <> 2 then
    raise exception 'Expected current preparation roster and instructions projections';
  end if;
  definition := replace(definition, old_people, $new$into people
 from public.profiles p
 where p.id in (select day.lecturer_id from private.course_preparation_days(r.id) day);$new$);
  execute replace(definition, old_acknowledge, $new$'can_acknowledge', private.lecturer_actor()
    and exists (select 1 from private.course_preparation_days(r.id) day where day.lecturer_id = auth.uid()),$new$);

  definition := pg_catalog.pg_get_functiondef('private.acknowledge_course_instructions(uuid,integer,uuid)'::regprocedure);
  if cardinality(string_to_array(definition, old_instructions_actor)) <> 2 then
    raise exception 'Expected one current instructions actor';
  end if;
  execute replace(definition, old_instructions_actor, $new$if not exists (
    select 1 from private.course_preparation_days(p_course_run_id) day where day.lecturer_id = auth.uid()
  ) then$new$);
end;
$migration$;

create or replace function private.save_readiness_task(
  p_course_run_id uuid, p_task_id uuid, p_payload jsonb, p_expected_version integer, p_request_id uuid
)
returns uuid language plpgsql security definer set search_path = '' as $$
declare
  task private.course_readiness_tasks;
  payload jsonb;
  result uuid;
  responsible uuid;
  due timestamptz;
  archive_task boolean;
begin
  if not private.has_permission('courses.manage') then
    raise exception 'Course management and MFA required' using errcode = '42501';
  end if;
  perform 1 from public.profiles where id = auth.uid() and active for share;
  if not found or not private.has_permission('courses.manage') then
    raise exception 'Course management and MFA required' using errcode = '42501';
  end if;
  perform 1 from public.course_runs where id = p_course_run_id for share;
  if not found then raise exception 'Course unavailable' using errcode = '42501'; end if;

  if p_payload is null or jsonb_typeof(p_payload) <> 'object'
    or (select count(*) from jsonb_object_keys(p_payload)) <> 5
    or exists (select 1 from jsonb_object_keys(p_payload) key
      where key not in ('title','responsible_user_id','required','due_at','archived'))
    or jsonb_typeof(p_payload->'title') <> 'string'
    or length(trim(p_payload->>'title')) not between 1 and 500
    or jsonb_typeof(p_payload->'required') <> 'boolean'
    or jsonb_typeof(p_payload->'archived') <> 'boolean' then
    raise exception 'Invalid preparation task' using errcode = '22023';
  end if;
  responsible := (p_payload->>'responsible_user_id')::uuid;
  due := nullif(p_payload->>'due_at','')::timestamptz;
  archive_task := (p_payload->>'archived')::boolean;
  if responsible is null or (due is not null and not isfinite(due)) then
    raise exception 'An active responsible course member is required' using errcode = '22023';
  end if;

  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('course-readiness:' || p_course_run_id::text,0));
  payload := jsonb_build_object('action','task_saved','run',p_course_run_id,'task',p_task_id,
    'values',p_payload,'version',p_expected_version);
  result := private.readiness_retry(p_request_id, payload);
  if result is not null then return result; end if;
  if p_task_id is not null then
    select * into task from private.course_readiness_tasks
      where id = p_task_id and course_run_id = p_course_run_id for update;
    if not found then raise exception 'Task unavailable' using errcode = '42501'; end if;
    if task.version is distinct from p_expected_version then
      raise exception 'Preparation task changed; reload' using errcode = 'PT409';
    end if;
  end if;

  -- Archived tasks retain their last assignee even after that assignment ends.
  if p_task_id is null or not archive_task or responsible is distinct from task.responsible_user_id then
    perform 1 from public.profiles where id = responsible and active for share;
    if not found or (responsible <> auth.uid() and not exists (
      select 1 from private.course_preparation_days(p_course_run_id) day where day.lecturer_id = responsible
    )) then
      raise exception 'An active responsible course member is required' using errcode = '22023';
    end if;
  end if;

  if p_task_id is null then
    if p_expected_version is distinct from 0 or archive_task then
      raise exception 'New task version required' using errcode = 'PT409';
    end if;
    insert into private.course_readiness_tasks(course_run_id,title,responsible_user_id,required,due_at)
      values (p_course_run_id, trim(p_payload->>'title'), responsible, (p_payload->>'required')::boolean, due)
      returning id into result;
  else
    update private.course_readiness_tasks set
      title = trim(p_payload->>'title'), responsible_user_id = responsible,
      required = (p_payload->>'required')::boolean, due_at = due,
      completed_at = case when title is distinct from trim(p_payload->>'title')
        or responsible_user_id is distinct from responsible then null else completed_at end,
      completed_by = case when title is distinct from trim(p_payload->>'title')
        or responsible_user_id is distinct from responsible then null else completed_by end,
      archived_at = case when archive_task then coalesce(archived_at,clock_timestamp()) end,
      version = version + 1
      where id = p_task_id;
    result := p_task_id;
  end if;
  return private.readiness_record(p_course_run_id, p_request_id, payload, result, 'task_saved',
    jsonb_build_object('before', case when task.id is not null then to_jsonb(task) end,
      'after', (select to_jsonb(t) from private.course_readiness_tasks t where t.id = result)));
end;
$$;

commit;
