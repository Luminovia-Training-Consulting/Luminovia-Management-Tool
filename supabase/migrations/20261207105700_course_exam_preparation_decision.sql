begin;

-- Keep the optional exam decision next to the versioned course requirement.
-- Only an intentional decision at the current revision completes "no exam".
alter table private.course_exam_settings add column without_exam_version integer;

create function private.course_preparation_exam_state(p_run_id uuid)
returns text language sql stable security definer set search_path = '' as $$
  select case
    -- Written exams have their own authoring lifecycle and need no PDF setting.
    when exists (select from private.course_text_exam_versions t where t.run_id=p_run_id)
      then 'prepared'
    when coalesce(s.required,true) and (
      exists (select from private.course_timed_exams e where e.run_id=p_run_id)
      or exists (select from private.course_exam_documents e
        join public.document_versions v on v.id=e.version_id
        join public.documents d on d.id=v.document_id
        where e.run_id=p_run_id and e.removed_at is null and e.audience='students'
          and private.course_student_exam_paper_current(e.id)
          and v.status='clean' and v.sha256 is not null and v.mime_type='application/pdf'
          and d.deleted_at is null)) then 'prepared'
    when s.required then 'required'
    when s.without_exam_version=s.version then 'none'
    else 'undecided' end
  from (select p_run_id as run_id) r
  left join private.course_exam_settings s on s.run_id=r.run_id;
$$;

create function private.confirm_course_without_exam(p_run_id uuid,p_expected_version integer)
returns integer language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  setting private.course_exam_settings%rowtype;
begin
  if not private.actor_active() or
     (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  perform 1 from public.profiles where id=actor and active for share;
  if not found or p_expected_version is null or p_expected_version < 0 then raise insufficient_privilege; end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(actor::text,0));
  perform 1 from public.course_runs where id=p_run_id and archived_at is null for share;
  if not found or not (private.has_permission('courses.manage') or exists (
      select from private.course_preparation_days(p_run_id) d where d.lecturer_id=actor
    )) or not exists (select from public.course_sessions s
      where s.course_run_id=p_run_id and s.ends_at>now()) then raise insufficient_privilege; end if;
  if private.course_preparation_exam_state(p_run_id)='prepared' then
    raise exception 'An exam is already linked to this course' using errcode='PT409';
  end if;
  insert into private.course_exam_settings(run_id) values(p_run_id) on conflict do nothing;
  select * into strict setting from private.course_exam_settings where run_id=p_run_id for update;
  if not setting.required and setting.without_exam_version=setting.version
    and p_expected_version in (setting.version,setting.version-1) then return setting.version; end if;
  if setting.version<>p_expected_version or setting.required then
    raise exception 'Exam decision changed or exam required' using errcode='PT409';
  end if;
  update private.course_exam_settings set without_exam_version=version+1, version=version+1,
    updated_by=actor,updated_at=clock_timestamp() where run_id=p_run_id returning version into setting.version;
  insert into public.audit_events(actor_id,action,resource_id,details)
    values(actor,'course.no_exam_confirmed',p_run_id,jsonb_build_object('version',setting.version));
  return setting.version;
end;
$$;
create function public.confirm_course_without_exam(p_run_id uuid,p_expected_version integer)
returns integer language sql security invoker set search_path = '' as $$
  select private.confirm_course_without_exam(p_run_id,p_expected_version);
$$;
revoke all on function private.course_preparation_exam_state(uuid),
  private.confirm_course_without_exam(uuid,integer),public.confirm_course_without_exam(uuid,integer)
  from public,anon,authenticated,service_role;
grant execute on function private.confirm_course_without_exam(uuid,integer),
  public.confirm_course_without_exam(uuid,integer) to authenticated;

do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.readiness_snapshot_for_start(uuid,boolean)'::regprocedure);
  declaration constant text := 'teaching_outlines jsonb;';
  marker constant text := $old$ checks := jsonb_build_array(
  jsonb_build_object('code','teaching_outline'$old$;
  projection constant text := $old$'teaching_outlines',teaching_outlines->'lecturers',$old$;
begin
  if cardinality(string_to_array(definition,declaration))<>2
    or cardinality(string_to_array(definition,marker))<>2
    or cardinality(string_to_array(definition,projection))<>2 then
    raise exception 'Expected the current operational course checklist';
  end if;
  definition := replace(definition,declaration,declaration || ' exam_state text;');
  definition := replace(definition,marker,$new$
 exam_state := private.course_preparation_exam_state(r.id);
 checks := jsonb_build_array(
  jsonb_build_object('code','exam','applicable',true,'complete',exam_state in ('none','prepared'),
    'blocking',false,'responsible',case when assigned then 'lecturer' else 'management' end,'href',null),
  jsonb_build_object('code','teaching_outline'$new$);
  execute replace(definition,projection,projection || $new$
    'exam_decision',jsonb_build_object('state',exam_state,
      'version',coalesce((select s.version from private.course_exam_settings s where s.run_id=r.id),0),
      'can_confirm_none',not p_background and exam_state='undecided' and coalesce(finish_at>now(),false)
        and (management or exists (select from private.course_preparation_days(r.id) d
          where d.lecturer_id=auth.uid()))),$new$);
end;
$migration$;

notify pgrst,'reload schema';
commit;
