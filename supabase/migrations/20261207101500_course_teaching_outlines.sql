begin;

-- Keep internal preparation separate from learner-facing materials. References
-- pin one scanned version and can be cleared by a lawful document deletion.
create table private.course_teaching_outlines (
  course_run_id uuid not null references public.course_runs(id) on delete cascade,
  lecturer_id uuid not null references public.profiles(id) on delete cascade,
  version_id uuid references public.document_versions(id) on delete set null,
  revision integer not null check (revision > 0),
  updated_at timestamptz not null default clock_timestamp(),
  primary key (course_run_id, lecturer_id)
);
create index course_teaching_outline_versions on private.course_teaching_outlines(version_id)
  where version_id is not null;
create index course_teaching_outline_lecturers on private.course_teaching_outlines(lecturer_id);
alter table private.course_teaching_outlines enable row level security;
revoke all on private.course_teaching_outlines from public, anon, authenticated, service_role;
create trigger permanent_deletion_fence
before insert or update or delete on private.course_teaching_outlines
for each row execute function private.guard_permanent_deletion();

-- This internal selector accepts only the actual author's clean personal
-- material. A later unshared file revision cannot change the approved bytes.
create function private.course_teaching_outline_file(p_version_id uuid, p_lecturer_id uuid)
returns table(version_id uuid, name text, mime_type text, size_bytes bigint, sha256 text)
language sql stable set search_path = '' as $$
  select v.id, v.original_name, v.mime_type, v.size_bytes, v.sha256
  from public.document_versions v
  join public.documents d on d.id = v.document_id
  where v.id = p_version_id and v.uploaded_by = p_lecturer_id
    and d.scope = 'personal' and d.kind = 'material'
    and d.owner_id = p_lecturer_id and d.uploaded_by = p_lecturer_id
    and d.deleted_at is null and v.status = 'clean' and v.sha256 ~ '^[0-9a-f]{64}$'
    and not private.course_document_is_dedicated(d.id)
    and not private.deletion_document_fenced(d.id)
$$;

-- Use the same allocation scope as date-based preparation. Response records
-- are available to managers and the current lecturer, never the company projection.
create function private.course_teaching_outline_checks(
  p_run_id uuid, p_background boolean, p_management boolean, p_open boolean
) returns jsonb language sql stable set search_path = '' as $$
  with assigned as (
    select distinct day.lecturer_id from private.course_preparation_days(p_run_id) day
  )
  select jsonb_build_object(
    'applicable', count(*) > 0 and (coalesce(p_open, false) or count(file.version_id) > 0),
    'complete', count(*) > 0 and count(file.version_id) = count(*),
    'lecturers', coalesce(jsonb_agg(jsonb_build_object(
      'lecturer_id', assigned.lecturer_id, 'display_name', profile.display_name,
      'revision', coalesce(outline.revision, 0),
      'can_upload', assigned.lecturer_id = auth.uid() and coalesce(p_open, false),
      'document', case when file.version_id is not null
        then jsonb_build_object('version_id', file.version_id, 'name', file.name) end
    ) order by profile.display_name, assigned.lecturer_id)
      filter (where not p_background and (p_management or assigned.lecturer_id = auth.uid())), '[]'::jsonb)
  )
  from assigned
  join public.profiles profile on profile.id = assigned.lecturer_id
  left join private.course_teaching_outlines outline
    on outline.course_run_id = p_run_id and outline.lecturer_id = assigned.lecturer_id
  left join lateral private.course_teaching_outline_file(outline.version_id, assigned.lecturer_id)
    file on true
$$;

-- Bind replacement to the displayed revision. Repeating the same successful
-- attachment returns its receipt without advancing the revision or rewriting audit history.
create function private.save_course_teaching_outline(
  p_run_id uuid, p_version_id uuid, p_expected_revision integer
) returns integer language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  current_outline private.course_teaching_outlines%rowtype;
  saved_revision integer;
begin
  if not private.actor_active() or
     (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  perform 1 from public.profiles where id = actor and active for share;
  if not found or not private.actor_active() or p_version_id is null or p_expected_revision is null then
    raise insufficient_privilege;
  end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(actor::text, 0));
  perform 1 from public.course_runs where id = p_run_id and archived_at is null for share;
  if not found or not exists (
    select 1 from private.course_preparation_days(p_run_id) day where day.lecturer_id = actor
  ) or not exists (
    select 1 from public.course_sessions s where s.course_run_id = p_run_id and s.ends_at > now()
  ) then raise insufficient_privilege; end if;
  perform 1 from public.documents d
    join public.document_versions v on v.document_id = d.id
    where v.id = p_version_id and d.owner_id = actor for share of d, v;
  if not found or not exists (
    select 1 from private.course_teaching_outline_file(p_version_id, actor)
  ) or not exists (
    select 1 from private.course_preparation_days(p_run_id) day where day.lecturer_id = actor
  ) then raise insufficient_privilege; end if;

  select * into current_outline from private.course_teaching_outlines
    where course_run_id = p_run_id and lecturer_id = actor for update;
  if current_outline.version_id = p_version_id then
    return current_outline.revision;
  end if;
  if coalesce(current_outline.revision, 0) <> p_expected_revision then
    raise exception 'Teaching outline changed' using errcode = 'PT409';
  end if;
  insert into private.course_teaching_outlines(course_run_id, lecturer_id, version_id, revision)
  values (p_run_id, actor, p_version_id, p_expected_revision + 1)
  on conflict (course_run_id, lecturer_id) do update
    set version_id = excluded.version_id, revision = excluded.revision, updated_at = clock_timestamp()
  returning revision into saved_revision;
  insert into public.audit_events(actor_id, action, resource_id, details)
    values (actor, 'course.teaching_outline_saved', p_run_id,
      jsonb_build_object('version_id', p_version_id, 'revision', saved_revision));
  return saved_revision;
end;
$$;

create function public.save_course_teaching_outline(
  p_run_id uuid, p_version_id uuid, p_expected_revision integer
) returns integer language sql security invoker set search_path = '' as $$
  select private.save_course_teaching_outline(p_run_id, p_version_id, p_expected_revision);
$$;

-- The file gateway checks these facts twice. It resolves a clean Storage path
-- with its service credentials only after the user-scoped database receipt.
create function private.course_teaching_outline_access(p_run_id uuid, p_version_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  result jsonb;
begin
  if not private.actor_active() or
     (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  select to_jsonb(file) into result from private.course_teaching_outlines outline
  join public.course_runs run on run.id = outline.course_run_id and run.archived_at is null
  join lateral private.course_teaching_outline_file(outline.version_id, outline.lecturer_id)
    file on true
  where outline.course_run_id = p_run_id and outline.version_id = p_version_id
    and (outline.lecturer_id = auth.uid() or private.has_permission('courses.manage'))
    and exists (select 1 from private.course_preparation_days(p_run_id) day
      where day.lecturer_id = outline.lecturer_id);
  if result is null then raise insufficient_privilege; end if;
  return result;
end;
$$;

create function public.course_teaching_outline_access(p_run_id uuid, p_version_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_teaching_outline_access(p_run_id, p_version_id);
$$;

revoke all on function private.course_teaching_outline_file(uuid, uuid),
  private.course_teaching_outline_checks(uuid, boolean, boolean, boolean),
  private.save_course_teaching_outline(uuid, uuid, integer),
  public.save_course_teaching_outline(uuid, uuid, integer),
  private.course_teaching_outline_access(uuid, uuid),
  public.course_teaching_outline_access(uuid, uuid)
from public, anon, authenticated, service_role;
grant execute on function private.save_course_teaching_outline(uuid, uuid, integer),
  public.save_course_teaching_outline(uuid, uuid, integer),
  private.course_teaching_outline_access(uuid, uuid),
  public.course_teaching_outline_access(uuid, uuid)
to authenticated;

do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.readiness_snapshot_for_start(uuid,boolean)'::regprocedure);
  relation_definition text := pg_catalog.pg_get_functiondef('private.deletion_course_owned_relations()'::regprocedure);
  declaration constant text := 'instruction_ok boolean; assigned boolean;';
  before_checks constant text := $old$ checks := jsonb_build_array(
  jsonb_build_object('code','delivery'$old$;
  projection constant text := $old$'prepared_days',prepared_days,'company_platform',company_platform,$old$;
  relation_marker constant text := '(''private.course_prepared_days'', ''course_run_id'', ''public.course_runs''),';
begin
  if cardinality(string_to_array(definition, declaration)) <> 2
    or cardinality(string_to_array(definition, before_checks)) <> 2
    or cardinality(string_to_array(definition, projection)) <> 2
    or cardinality(string_to_array(relation_definition, relation_marker)) <> 2 then
    raise exception 'Expected the active course readiness and deletion projections';
  end if;
  definition := replace(definition, declaration, declaration || ' teaching_outlines jsonb;');
  definition := replace(definition, before_checks, $new$
 teaching_outlines := private.course_teaching_outline_checks(r.id,p_background,management,finish_at>now());
 checks := jsonb_build_array(
  jsonb_build_object('code','teaching_outline','applicable',(teaching_outlines->>'applicable')::boolean,
    'complete',(teaching_outlines->>'complete')::boolean,'blocking',false,
    'responsible','lecturer','href',null),
  jsonb_build_object('code','delivery'$new$);
  execute replace(definition, projection, projection ||
    '''teaching_outlines'',teaching_outlines->''lecturers'',');
  execute replace(relation_definition, relation_marker, relation_marker ||
    '(''private.course_teaching_outlines'', ''course_run_id'', ''public.course_runs''),');
end;
$migration$;

notify pgrst, 'reload schema';
commit;
