begin;

-- Keep configurable flags separate from preparation receipts. The native
-- settings writer still preserves private joining details and instructions.
create function private.platform_json_course_readiness(
  p_run uuid,p_revision text,p_patch jsonb,p_request uuid
) returns jsonb language plpgsql volatile security invoker set search_path = '' as $$
declare
  cfg private.course_readiness_settings%rowtype;
  values_json jsonb;
  version_number integer;
  fields constant text[] := array['materials_required','customer_required','contact_required',
    'agreement_required','instructions_required','preparation_deadline'];
begin
  if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
  if p_patch is not null then
    perform 1 from public.profiles where id = auth.uid() and active for share;
    if not found or not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
    perform 1 from public.course_runs where id = p_run and archived_at is null for share;
    if not found then raise insufficient_privilege; end if;
    perform pg_advisory_xact_lock(hashtextextended('course-readiness:' || p_run::text,0));
  end if;
  select * into cfg from private.course_readiness_settings where course_run_id = p_run;
  version_number := coalesce(cfg.version,0);
  values_json := jsonb_build_object('materials_required',coalesce(cfg.materials_required,true),
    'customer_required',coalesce(cfg.customer_required,true),'contact_required',coalesce(cfg.contact_required,true),
    'agreement_required',coalesce(cfg.agreement_required,true),'instructions_required',coalesce(cfg.instructions_required,false),
    'preparation_deadline',cfg.preparation_deadline);
  if p_patch is null then return jsonb_build_object('id',p_run,'revision',version_number::text,
    'values',values_json,'editable',to_jsonb(fields)); end if;
  if p_revision is distinct from version_number::text then
    raise exception 'Course readiness changed; review its current settings' using errcode = 'PT409';
  end if;
  if p_patch - fields <> '{}'::jsonb or exists (
    select from jsonb_each(p_patch) field
    where (
      field.key <> 'preparation_deadline' and jsonb_typeof(field.value) is distinct from 'boolean'
    ) or (
      field.key = 'preparation_deadline' and field.value <> 'null'::jsonb
      and (jsonb_typeof(field.value) is distinct from 'string' or (field.value#>>'{}') !~
        '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})$')
    )
  ) then raise invalid_parameter_value using message = 'Invalid course readiness fields'; end if;
  if values_json || p_patch is distinct from values_json then
    perform private.save_readiness_settings(p_run,values_json || p_patch || jsonb_build_object(
      'meeting_url',coalesce(cfg.meeting_url,''),'instructions',coalesce(cfg.instructions,'')),version_number,p_request);
  end if;
  return private.platform_json_course_readiness(p_run,null,null,null);
end;
$$;

-- Allow the native outline read scope. A management role by itself never
-- acquires lecturer authorship or authority to attach someone else's upload.
create function private.platform_json_course_outline(
  p_run uuid,p_revision text,p_patch jsonb
) returns jsonb language plpgsql volatile security invoker set search_path = '' as $$
declare
  actor uuid := auth.uid();
  manager boolean := private.has_permission('courses.manage');
  assigned boolean;
  has_future boolean;
  projection jsonb;
  revision_number integer;
  document_version uuid;
  existing_version jsonb;
begin
  if p_patch is not null then
    perform 1 from public.profiles where id = actor and active for share;
    if not found then raise insufficient_privilege; end if;
    perform pg_advisory_xact_lock(hashtextextended(actor::text,0));
    perform 1 from public.course_runs where id = p_run and archived_at is null for share;
    if not found then raise insufficient_privilege; end if;
  end if;
  assigned := exists (select from private.course_preparation_days(p_run) day where day.lecturer_id = actor);
  if not manager and not assigned then raise insufficient_privilege; end if;
  select exists (select from public.course_sessions where course_run_id = p_run and ends_at > now()) into has_future;
  select coalesce((select outline.revision from private.course_teaching_outlines outline
    where outline.course_run_id = p_run and outline.lecturer_id = actor),0) into revision_number;
  if p_patch is null then
    projection := private.course_teaching_outline_checks(p_run,false,manager,has_future);
    select item->'document'->'version_id' into existing_version
      from jsonb_array_elements(projection->'lecturers') entry(item)
      where item->>'lecturer_id' = actor::text;
    return jsonb_build_object('id',p_run,'revision',revision_number::text,'values',
      jsonb_strip_nulls(jsonb_build_object('can_update',assigned and has_future,
        'outlines',projection->'lecturers','version_id',existing_version)),
      'editable',case when assigned and has_future then '["version_id"]'::jsonb else '[]'::jsonb end);
  end if;
  if not assigned or not has_future then raise insufficient_privilege; end if;
  if p_revision is distinct from revision_number::text then
    raise exception 'Teaching outline changed; review the current outline' using errcode = 'PT409';
  end if;
  if p_patch - 'version_id' <> '{}'::jsonb or jsonb_typeof(p_patch->'version_id') is distinct from 'string'
      or (p_patch->>'version_id') !~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' then
    raise invalid_parameter_value using message = 'Select one exact scanned teaching outline version';
  end if;
  document_version := (p_patch->>'version_id')::uuid;
  perform private.save_course_teaching_outline(p_run,document_version,revision_number);
  return private.platform_json_course_outline(p_run,null,null);
end;
$$;

-- Exam configuration never calls the full examination view, which also
-- projects submission and grade records for the authorised grading screens.
create function private.platform_json_course_exam(
  p_run uuid,p_revision text,p_patch jsonb
) returns jsonb language plpgsql volatile security invoker set search_path = '' as $$
declare
  context jsonb;
  settings private.course_exam_settings%rowtype;
  schedule private.course_timed_exams%rowtype;
  proposed jsonb;
  revision_token text;
  field text;
  instant constant text := '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})$';
  schedule_values jsonb;
  editable jsonb := '["required"]'::jsonb;
begin
  if p_patch is null then
    context := private.course_submission_context(p_run);
  else
    context := private.lock_course_submission_settings_actor(p_run);
  end if;
  if not private.course_submission_write_enabled() or not private.course_exam_editor(context)
      or not (coalesce((context->>'manager')::boolean,false) or coalesce((context->>'teacher')::boolean,false)) then
    raise insufficient_privilege;
  end if;
  select * into settings from private.course_exam_settings where run_id = p_run;
  select * into schedule from private.course_timed_exams where run_id = p_run;
  revision_token := coalesce(settings.version,0)::text || ':' || coalesce(schedule.version,0)::text;
  if schedule.run_id is not null then
    schedule_values := jsonb_build_object('title',schedule.title,'visible_from',schedule.visible_from,
      'starts_at',schedule.starts_at,'ends_at',schedule.ends_at,'pass_percent',schedule.pass_percent);
  end if;
  if p_patch is null then
    if schedule_values is not null and not exists (select from private.course_exam_results where run_id = p_run)
      and not exists (select from private.course_submissions where run_id = p_run and is_exam and withdrawn_at is null) then
      editable := editable || '["schedule"]'::jsonb;
    end if;
    return jsonb_build_object('id',p_run,'revision',revision_token,'values',jsonb_build_object(
      'required',coalesce(settings.required,false),'schedule',schedule_values,
      'results_published',schedule.published_at is not null),'editable',editable);
  end if;
  if p_revision is distinct from revision_token then
    raise exception 'Course examination configuration changed; review the current exam' using errcode = 'PT409';
  end if;
  if p_patch - array['required','schedule'] <> '{}'::jsonb
      or (p_patch ? 'required' and jsonb_typeof(p_patch->'required') is distinct from 'boolean') then
    raise invalid_parameter_value using message = 'Invalid examination configuration fields';
  end if;
  if p_patch ? 'schedule' then
    proposed := p_patch->'schedule';
    if jsonb_typeof(proposed) is distinct from 'object'
      or proposed - array['title','visible_from','starts_at','ends_at','pass_percent'] <> '{}'::jsonb
      or jsonb_typeof(proposed->'title') is distinct from 'string'
      or jsonb_typeof(proposed->'pass_percent') is distinct from 'number'
      or (proposed->>'pass_percent') !~ '^[0-9]{1,3}$'
      or p_patch->'required' = 'false'::jsonb then
      raise invalid_parameter_value using message = 'An examination schedule requires a title, times and a passing score';
    end if;
    foreach field in array array['visible_from','starts_at','ends_at'] loop
      if jsonb_typeof(proposed->field) is distinct from 'string'
        or (proposed->>field) !~ instant then
        raise invalid_parameter_value using message = 'Examination times require explicit offsets';
      end if;
    end loop;
    if proposed is distinct from schedule_values or not coalesce(settings.required,false) then
      perform private.save_course_exam_schedule(p_run,proposed->>'title',(proposed->>'visible_from')::timestamptz,
        (proposed->>'starts_at')::timestamptz,(proposed->>'ends_at')::timestamptz,
        (proposed->>'pass_percent')::integer,coalesce(schedule.version,0));
    end if;
  elsif (p_patch->>'required')::boolean is distinct from coalesce(settings.required,false) then
    perform private.set_course_exam_required(p_run,(p_patch->>'required')::boolean,coalesce(settings.version,0));
  end if;
  return private.platform_json_course_exam(p_run,null,null);
end;
$$;

-- The native head is single-valued. Writing a draft on top of a published
-- or bank-authored head would change what learners can take, so only an
-- unconfigured head or an ordinary authored draft is editable here.
create function private.platform_json_course_quiz_draft(
  p_run uuid,p_revision text,p_patch jsonb
) returns jsonb language plpgsql volatile security invoker set search_path = '' as $$
declare
  context jsonb;
  quiz private.course_quiz_versions%rowtype;
  values_json jsonb;
  proposed jsonb;
  questions jsonb;
  draft_editable boolean;
  revision_number integer;
begin
  if p_patch is not null then perform private.lock_course_premium(p_run); end if;
  context := private.course_workspace_context(p_run);
  if (context->>'lms_enabled')::boolean is not true or (context->>'staff')::boolean is not true then
    raise insufficient_privilege;
  end if;
  select version.* into quiz from private.course_quizzes head
  join private.course_quiz_versions version on version.run_id = head.run_id and version.version = head.version
  where head.run_id = p_run;
  revision_number := coalesce(quiz.version,0);
  draft_editable := not coalesce(quiz.published,false) and not exists (
    select from private.course_quiz_bank_sources where run_id = p_run and quiz_version = revision_number
    union all
    select from private.course_quiz_pool_blueprints where run_id = p_run and quiz_version = revision_number
  );
  values_json := jsonb_build_object('questions',coalesce(quiz.questions,'[]'::jsonb),
    'pass_percent',coalesce(quiz.pass_percent,80),'max_attempts',coalesce(quiz.max_attempts,3));
  if p_patch is null then
    return jsonb_build_object('id',p_run,'revision',revision_number::text,'values',values_json || jsonb_build_object(
      'published',coalesce(quiz.published,false),'can_update',draft_editable),
      'editable',case when draft_editable and revision_number > 0 then '["questions","pass_percent","max_attempts"]'::jsonb else '[]'::jsonb end);
  end if;
  if p_revision is distinct from revision_number::text then
    raise exception 'Quiz changed; review the current draft' using errcode = 'PT409';
  end if;
  if not draft_editable then
    raise exception 'Use the native editor for a published or sourced quiz' using errcode = 'PT409';
  end if;
  proposed := values_json || p_patch;
  if p_patch - array['questions','pass_percent','max_attempts'] <> '{}'::jsonb
    or jsonb_typeof(proposed->'questions') is distinct from 'array'
    or jsonb_typeof(proposed->'pass_percent') is distinct from 'number'
    or (proposed->>'pass_percent') !~ '^([5-9][0-9]|100)$'
    or jsonb_typeof(proposed->'max_attempts') is distinct from 'number'
    or (proposed->>'max_attempts') !~ '^([1-9]|10)$' then
    raise invalid_parameter_value using message = 'Invalid course quiz draft fields';
  end if;
  if jsonb_array_length(proposed->'questions') not between 1 and 20 then
    raise invalid_parameter_value using message = 'Enter one to twenty authored quiz questions';
  end if;
  select jsonb_agg(private.validated_bank_quiz_item(question) order by position) into questions
  from jsonb_array_elements(proposed->'questions') with ordinality item(question,position);
  proposed := proposed || jsonb_build_object('questions',questions);
  if proposed is distinct from values_json then
    perform private.course_workspace_action(p_run,'quiz_config',proposed || '{"published":false}'::jsonb,revision_number);
  end if;
  return private.platform_json_course_quiz_draft(p_run,null,null);
end;
$$;

-- Edit only the native Studio draft. Both head versions form its revision,
-- while existing review decisions and learner publication stay in the Studio.
create function private.platform_json_course_curriculum(
  p_run uuid,p_revision text,p_patch jsonb
) returns jsonb language plpgsql volatile security invoker set search_path = '' as $$
declare
  context jsonb;
  draft private.course_content_drafts%rowtype;
  published private.course_content_revisions%rowtype;
  review_state text;
  revision_token text;
  base_content jsonb;
  proposed jsonb;
  editable boolean;
begin
  if p_patch is not null then perform private.lock_course_premium(p_run); end if;
  context := private.course_workspace_context(p_run);
  if (context->>'lms_enabled')::boolean is not true or (context->>'staff')::boolean is not true then
    raise insufficient_privilege;
  end if;
  select * into draft from private.course_content_drafts where course_run_id = p_run;
  select * into published from private.course_content_revisions where course_run_id = p_run order by version desc limit 1;
  select state into review_state from private.course_curriculum_reviews where run_id = p_run
    and published_version = draft.base_version and draft_version = draft.version and state <> 'cancelled';
  editable := not coalesce(review_state in ('requested','approved','scheduled'),false);
  revision_token := coalesce(published.version,0)::text || ':' || coalesce(draft.version,0)::text;
  base_content := coalesce(draft.content,published.content,'{"modules":[]}'::jsonb);
  if p_patch is null then
    return jsonb_build_object('id',p_run,'revision',revision_token,'editable',
      case when editable then '["content"]'::jsonb else '[]'::jsonb end,'values',jsonb_build_object(
        'content',base_content,'published_version',coalesce(published.version,0),
        'draft_version',coalesce(draft.version,0),'review_state',review_state));
  end if;
  if p_revision is distinct from revision_token or not editable then
    raise exception 'Course curriculum draft or review changed; reopen the Studio' using errcode = 'PT409';
  end if;
  proposed := p_patch->'content';
  if p_patch - 'content' <> '{}'::jsonb or not coalesce(private.course_authoring_content_valid(proposed),false) then
    raise invalid_parameter_value using message = 'Invalid native course curriculum content';
  end if;
  -- Existing historical links can remain in the authored document. Newly
  -- submitted links must point to a currently authorised same-course share.
  if exists (
    select from (
      select (value#>>'{}')::uuid as resource_id from jsonb_path_query(proposed,'$.modules[*].lessons[*].material_ids[*]') item(value)
      except
      select (value#>>'{}')::uuid from jsonb_path_query(base_content,'$.modules[*].lessons[*].material_ids[*]') item(value)
    ) added where not exists (
      select from private.course_resources material where material.id = added.resource_id and material.run_id = p_run
        and material.removed_at is null and private.course_resource_allowed(material.id)
    )
  ) then raise insufficient_privilege using message = 'Course lesson material unavailable'; end if;
  if draft.version is null or proposed is distinct from base_content then
    perform private.course_content_action(p_run,'save_draft',jsonb_build_object('content',proposed,
      'published_version',coalesce(published.version,0),'draft_version',coalesce(draft.version,0)));
  end if;
  return private.platform_json_course_curriculum(p_run,null,null);
end;
$$;

-- This plan handler is never exposed directly. Its operations remain scoped
-- to a course and use the owning writer's version and permission checks.
create function private.platform_json_course_tools(
  p_action text,p_kind text,p_id uuid,p_revision text,p_values jsonb,p_request_id uuid
) returns jsonb language plpgsql volatile security definer set search_path = '' set timezone = 'UTC' as $$
declare
  patch jsonb := coalesce(p_values,'{}'::jsonb);
begin
  perform private.require_catalogue_json_actor();
  if p_action is null or p_action not in ('read','update') or p_id is null
      or jsonb_typeof(patch) is distinct from 'object'
      or octet_length(patch::text) > (case p_kind when 'course_curriculum_draft' then 500020 else 160000 end) then
    raise invalid_parameter_value using message = 'Invalid course tools operation';
  end if;
  if p_action = 'read' then
    if p_revision is not null or patch <> '{}'::jsonb then raise invalid_parameter_value; end if;
    patch := null;
  elsif p_request_id is null or p_revision is null or patch = '{}'::jsonb then
    raise invalid_parameter_value;
  end if;
  if not exists (select from public.course_runs where id = p_id and archived_at is null) then
    raise insufficient_privilege;
  end if;
  case p_kind
  when 'course_teaching_outline' then return private.platform_json_course_outline(p_id,p_revision,patch);
  when 'course_readiness' then return private.platform_json_course_readiness(p_id,p_revision,patch,p_request_id);
  when 'course_exam_configuration' then return private.platform_json_course_exam(p_id,p_revision,patch);
  when 'course_quiz_draft' then return private.platform_json_course_quiz_draft(p_id,p_revision,patch);
  when 'course_curriculum_draft' then return private.platform_json_course_curriculum(p_id,p_revision,patch);
  else raise invalid_parameter_value using message = 'Unknown course tools resource';
  end case;
end;
$$;
revoke all on function private.platform_json_course_outline(uuid,text,jsonb),
  private.platform_json_course_readiness(uuid,text,jsonb,uuid),private.platform_json_course_exam(uuid,text,jsonb),
  private.platform_json_course_quiz_draft(uuid,text,jsonb),private.platform_json_course_curriculum(uuid,text,jsonb),
  private.platform_json_course_tools(text,text,uuid,text,jsonb,uuid)
from public,anon,authenticated,service_role;

commit;
