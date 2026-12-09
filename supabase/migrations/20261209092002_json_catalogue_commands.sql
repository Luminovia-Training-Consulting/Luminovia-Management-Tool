begin;

-- Keep exact retry receipts without retaining private field values. Account
-- deletion takes these receipts with it; deleting a target never resurrects it.
create table private.course_catalogue_json_receipts (
  actor_id uuid not null references public.profiles(id) on delete cascade,
  request_id uuid not null,
  request_digest bytea not null check (octet_length(request_digest) = 32),
  primary key (actor_id,request_id)
);
alter table private.course_catalogue_json_receipts enable row level security;
revoke all on private.course_catalogue_json_receipts from public,anon,authenticated,service_role;
alter function private.deletion_scope(text,uuid) rename to deletion_scope_before_catalogue_json;
create function private.deletion_scope(p_kind text,p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  scope jsonb := private.deletion_scope_before_catalogue_json(p_kind,p_id);
begin
  if p_kind = 'account' then
    scope := private.deletion_add_scope(scope,'private.course_catalogue_json_receipts',
      format('x.actor_id=%L::uuid',p_id));
  end if;
  return scope;
end;
$$;
revoke all on function private.deletion_scope(text,uuid),private.deletion_scope_before_catalogue_json(text,uuid)
  from public,anon,authenticated,service_role;
create trigger permanent_deletion_fence before insert or update or delete
  on private.course_catalogue_json_receipts for each row execute function private.guard_permanent_deletion();

-- Retain identical taxonomy links during ordinary edits. An archived topic
-- remains a valid historical link, but selecting it afresh is still barred.
do $migration$
declare
  definition text := pg_get_functiondef('private.save_course_template(uuid,jsonb)'::regprocedure);
  anchor constant text := 'delete from public.course_template_topics where template_id=target;insert into public.course_template_topics(template_id,topic_id) select target,unnest(topic_ids);';
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the current template taxonomy writer';
  end if;
  execute replace(definition,anchor,$change$
  delete from public.course_template_topics where template_id=target and not (topic_id = any(topic_ids));
  insert into public.course_template_topics(template_id,topic_id) select target,requested.id from unnest(topic_ids) requested(id)
  where not exists (select from public.course_template_topics retained where retained.template_id=target and retained.topic_id=requested.id);
  $change$);
end;
$migration$;

-- The JSON editor is a staff workflow. Domain commands retain their existing
-- permissions and narrower distinctions between owner, admin and management.
create function private.require_catalogue_json_actor() returns void
language plpgsql stable security invoker set search_path = '' as $$
begin
  if (select edition from private.installation_identity) is distinct from 'internal'
      or not private.has_role(array['owner','admin','management']) then
    raise insufficient_privilege;
  end if;
end;
$$;

-- Snapshot only the allowlisted form. The token incorporates native revisions
-- and available actions alongside the displayed values but exposes no secrets.
create function private.course_catalogue_json_read(p_kind text,p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' set timezone = 'UTC' as $$
declare
  values_json jsonb;
  editable text[] := array[]::text[];
  dependencies jsonb := '{}'::jsonb;
  org public.organisations%rowtype;
  course public.course_templates%rowtype;
  run public.course_runs%rowtype;
  offer public.jobs%rowtype;
  offers jsonb;
  lms jsonb;
  policy jsonb;
  exam private.course_exam_settings%rowtype;
  token text;
begin
  perform private.require_catalogue_json_actor();
  if p_id is null or p_kind is null
      or p_kind not in ('company','company_lms','lecturer','course_template','course_run') then
    raise invalid_parameter_value using message = 'Unknown catalogue JSON resource';
  end if;

  case p_kind
  when 'company' then
    if not private.has_permission('organisations.manage') then raise insufficient_privilege; end if;
    select * into org from public.organisations where id = p_id;
    if not found then raise insufficient_privilege; end if;
    values_json := jsonb_build_object('name',org.name,'country',org.country,'time_zone',org.time_zone,
      'industry',org.industry,'city',org.city,'tags',org.tags,'archived',org.archived_at is not null,
      'private_notes',coalesce((select d.private_notes from public.organisation_private_details d where d.organisation_id = p_id),''));
    editable := array['name','country','time_zone','industry','city','tags','private_notes','archived'];
    if org.archived_at is null and private.has_permission('jobs.manage') then
      policy := private.organisation_assignment_customer_settings(p_id);
      if policy is not null then
        values_json := values_json || jsonb_build_object('assignment_customer_visibility',policy - 'revision');
        editable := array_append(editable,'assignment_customer_visibility');
        dependencies := jsonb_build_object('assignment_visibility_revision',policy->'revision');
      end if;
    end if;

  when 'company_lms' then
    lms := private.company_lms_activation(p_id);
    values_json := lms - array['version','can_delegate'];
    if private.is_company_premium_admin() then editable := array_append(editable,'entitled'); end if;
    if (lms->>'can_delegate')::boolean then
      editable := array_append(editable,'delegated');
      if (lms->>'entitled')::boolean then editable := array_append(editable,'active'); end if;
    end if;
    dependencies := jsonb_build_object('lms_version',lms->'version');

  when 'lecturer' then
    if not private.lecturer_user(p_id) then raise insufficient_privilege; end if;
    values_json := private.managed_profile(p_id);
    editable := array['display_name','locale','time_zone'];
    if private.has_permission('qualifications.verify') then
      values_json := values_json || jsonb_build_object('expertise_topic_ids',coalesce((
        select jsonb_agg(topic_id order by topic_id) from public.lecturer_topics where user_id = p_id
      ),'[]'::jsonb));
      dependencies := jsonb_build_object('verified_topic_ids',coalesce((
        select jsonb_agg(topic_id order by topic_id) from public.lecturer_topics where user_id = p_id and verified
      ),'[]'::jsonb));
      editable := array_append(editable,'expertise_topic_ids');
    end if;

  when 'course_template' then
    if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
    select * into course from public.course_templates where id = p_id;
    if not found then raise insufficient_privilege; end if;
    values_json := jsonb_build_object('title',course.title,'description',course.description,
      'syllabus',course.syllabus,'prerequisites',course.prerequisites,'exam_required',course.exam_required,
      'archived',course.archived_at is not null,'owner_organisation_id',course.owner_organisation_id,
      'planning_budget',private.course_template_planning_budget(p_id),'topic_ids',coalesce((
        select jsonb_agg(topic_id order by topic_id) from public.course_template_topics where template_id = p_id
      ),'[]'::jsonb));
    if not exists (select from public.course_runs r join public.jobs j on j.course_run_id = r.id
      where r.template_id = p_id and j.status in ('published','filled')) then
      editable := array['title','description','syllabus','prerequisites','topic_ids','exam_required','planning_budget','archived'];
      if course.owner_organisation_id is null and course.building_block_id is null
          and course.building_block_source_id is null then
        editable := array_append(editable,'owner_organisation_id');
      end if;
    end if;

  when 'course_run' then
    if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
    select * into run from public.course_runs where id = p_id;
    if not found then raise insufficient_privilege; end if;
    select * into exam from private.course_exam_settings where run_id = p_id;
    values_json := jsonb_build_object('template_id',run.template_id,'organisation_id',run.organisation_id,
      'time_zone',run.time_zone,'delivery_type',run.delivery_type,'venue',run.venue,'teaching_language',run.teaching_language,
      'published',run.published,'archived',run.archived_at is not null,'exam_required',coalesce(exam.required,false),
      'sessions',coalesce((select jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at)
        order by slot.starts_at,slot.id) from public.course_sessions slot where slot.course_run_id = p_id),'[]'::jsonb));
    editable := array['venue'];
    if not exists (select from public.jobs where course_run_id = p_id and status in ('published','filled')) then
      editable := array_append(editable,'archived');
    end if;
    select coalesce(jsonb_agg(jsonb_build_array(j.id,j.lifecycle_version) order by j.id),'[]'::jsonb)
      into offers from public.jobs j where j.course_run_id = p_id;
    if jsonb_array_length(offers) = 0 then
      editable := editable || array['template_id','time_zone','delivery_type','sessions','teaching_language'];
      if private.standalone_course_company_reassignable(run) then editable := array_append(editable,'organisation_id'); end if;
    elsif jsonb_array_length(offers) = 1 and private.has_permission('jobs.manage') then
      select * into offer from public.jobs where course_run_id = p_id;
      if private.can_edit_linked_course_details(offer) then
        editable := editable || array['template_id','time_zone','delivery_type'];
      end if;
      if private.can_edit_job_schedule(offer) then editable := array_append(editable,'sessions'); end if;
      if private.job_company_reassignable(offer.id) then editable := array_append(editable,'organisation_id'); end if;
    end if;
    if private.course_company_premium_enabled(p_id) and run.archived_at is null
      and private.course_exam_editor(private.course_workspace_context(p_id)) then
      editable := array_append(editable,'exam_required');
    end if;
    dependencies := jsonb_build_object('offers',offers,'exam_version',coalesce(exam.version,0));
  end case;

  token := encode(extensions.digest(convert_to(jsonb_build_array(p_kind,p_id,editable,values_json,dependencies)::text,'UTF8'),'sha256'),'hex');
  return jsonb_build_object('kind',p_kind,'id',p_id,'revision',token,'editable',to_jsonb(editable),'values',values_json);
end;
$$;

-- Check only submitted properties. The existing native writers validate
-- domain constraints and reject stale related records as before.
create function private.validate_catalogue_json_patch(p_patch jsonb) returns void
language plpgsql stable security invoker set search_path = '' as $$
declare
  field record;
  expected text;
  instant constant text := '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})$';
  uuid_pattern constant text := '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$';
begin
  for field in select key,value from jsonb_each(p_patch)
  loop
    expected := case
      when field.key in ('archived','entitled','active','delegated','exam_required') then 'boolean'
      when field.key in ('tags','topic_ids','expertise_topic_ids','sessions') then 'array'
      when field.key in ('planning_budget','assignment_customer_visibility') then 'object'
      else 'string' end;
    if field.value = 'null'::jsonb and field.key in ('country','organisation_id','owner_organisation_id','planning_budget','teaching_language') then
      continue;
    end if;
    if jsonb_typeof(field.value) is distinct from expected then
      raise invalid_parameter_value using message = 'Catalogue JSON field has the wrong type';
    end if;
    case field.key
    when 'template_id','organisation_id','owner_organisation_id' then
      if (field.value#>>'{}') !~* uuid_pattern then raise invalid_parameter_value; end if;
    when 'locale','teaching_language' then
      if (field.value#>>'{}') not in ('de','en') then raise invalid_parameter_value; end if;
    when 'delivery_type' then
      if (field.value#>>'{}') not in ('online','onsite') then raise invalid_parameter_value; end if;
    when 'tags','topic_ids','expertise_topic_ids' then
      if jsonb_array_length(field.value) > (case field.key when 'tags' then 20 else 50 end) or exists (
        select from jsonb_array_elements(field.value) item
        where jsonb_typeof(item) <> 'string'
          or (field.key = 'tags' and length(item#>>'{}') > 60)
          or (field.key <> 'tags' and (item#>>'{}') !~* uuid_pattern)
      ) then raise invalid_parameter_value; end if;
    when 'sessions' then
      if jsonb_array_length(field.value) not between 1 and 60 or exists (
        select from jsonb_array_elements(field.value) item
        where jsonb_typeof(item) <> 'object' or item - array['starts_at','ends_at'] <> '{}'::jsonb
          or coalesce(item->>'starts_at','') !~ instant or coalesce(item->>'ends_at','') !~ instant
      ) then raise invalid_parameter_value using message = 'Session starts and ends require explicit offsets'; end if;
    when 'assignment_customer_visibility' then
      if field.value - array['mode','lead_hours'] <> '{}'::jsonb
          or jsonb_typeof(field.value->'mode') is distinct from 'string'
          or (field.value->>'mode') not in ('inherit','scheduled','on_confirmation','management_only')
          or jsonb_typeof(field.value->'lead_hours') is distinct from 'number'
          or (field.value->>'lead_hours') !~ '^[0-9]{1,4}$' then raise invalid_parameter_value; end if;
    else
      null;
    end case;
  end loop;
end;
$$;

create function private.course_catalogue_json_apply(p_kind text,p_id uuid,p_revision text,p_patch jsonb,p_request_id uuid)
returns jsonb language plpgsql volatile security definer set search_path = '' set timezone = 'UTC' as $$
declare
  actor uuid := auth.uid();
  current_snapshot jsonb;
  proposed jsonb;
  current_values jsonb;
  current_lms jsonb;
  result jsonb;
  changed jsonb;
  receipt_digest bytea;
  incoming_digest bytea;
  native_request uuid;
  topic_id uuid;
  next_topics uuid[];
  offer_count integer;
  offer_version integer;
  field text;
begin
  perform private.require_catalogue_json_actor();
  if p_id is null or p_request_id is null or coalesce(p_revision,'') !~ '^[0-9a-f]{64}$'
      or jsonb_typeof(p_patch) is distinct from 'object' or p_patch = '{}'::jsonb
      or octet_length(p_patch::text) > 196608 then raise invalid_parameter_value; end if;
  if p_kind not in ('company','company_lms','lecturer','course_template','course_run') or p_kind is null then
    raise invalid_parameter_value using message = 'Unknown catalogue JSON resource';
  end if;

  -- Pin current role first, following the account writer's advisory ordering.
  -- Resource locks match the normal screens so edits there invalidate this token.
  if p_kind = 'lecturer' then
    perform pg_advisory_xact_lock(hashtextextended('portal-user-activation',0));
  end if;
  perform 1 from public.profiles where id = actor and active for share;
  if not found then raise insufficient_privilege; end if;
  perform 1 from public.user_roles where user_id = actor order by role for share;
  perform private.require_catalogue_json_actor();
  perform pg_advisory_xact_lock(hashtextextended('catalogue-json:' || actor || ':' || p_request_id,0));
  native_request := md5('catalogue-json:' || actor || ':' || p_request_id)::uuid;
  case p_kind
  when 'company','company_lms' then
    if not private.has_permission('organisations.manage') then raise insufficient_privilege; end if;
    perform 1 from public.organisations where id = p_id for update;
  when 'lecturer' then
    if not private.has_permission('users.manage') or not private.account_target_manageable(p_id) then raise insufficient_privilege; end if;
    perform 1 from public.profiles where id = p_id for no key update;
  when 'course_template' then
    if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
    perform 1 from public.course_templates where id = p_id for update;
  when 'course_run' then
    if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
    perform pg_advisory_xact_lock(hashtextextended('job-request:' || actor::text || native_request::text,0));
    perform 1 from public.jobs where course_run_id = p_id order by id for update;
    perform 1 from public.course_runs where id = p_id for update;
  end case;
  if not found then raise insufficient_privilege; end if;
  current_snapshot := private.course_catalogue_json_read(p_kind,p_id);
  current_values := current_snapshot->'values';

  incoming_digest := extensions.digest(convert_to(jsonb_build_array(p_kind,p_id,p_revision,p_patch)::text,'UTF8'),'sha256');
  select r.request_digest into receipt_digest from private.course_catalogue_json_receipts r
  where r.actor_id = actor and r.request_id = p_request_id;
  if found then
    if receipt_digest <> incoming_digest then
      raise exception 'Catalogue JSON request already used' using errcode = 'PT409';
    end if;
    return current_snapshot;
  end if;
  if p_revision is distinct from current_snapshot->>'revision' then
    raise exception 'Catalogue JSON record changed; reload for review' using errcode = 'PT409';
  end if;
  if exists (select from jsonb_object_keys(p_patch) item where not ((current_snapshot->'editable') ? item)) then
    raise insufficient_privilege using message = 'Catalogue JSON field is unavailable for editing';
  end if;
  perform private.validate_catalogue_json_patch(p_patch);
  select coalesce(jsonb_object_agg(k,v),'{}'::jsonb) into changed
  from jsonb_each(p_patch) patch(k,v) where v is distinct from current_values->k;
  proposed := current_values || changed;

  if changed <> '{}'::jsonb then
    case p_kind
    when 'company' then
      if changed ? 'assignment_customer_visibility' then
        if (proposed->>'archived')::boolean then
          raise invalid_parameter_value using message = 'Assignment settings require an active company';
        end if;
        perform private.save_organisation_assignment_customer_settings(p_id,
          proposed#>>'{assignment_customer_visibility,mode}', (proposed#>>'{assignment_customer_visibility,lead_hours}')::integer,
          (private.organisation_assignment_customer_settings(p_id)->>'revision')::integer);
      end if;
      if changed - 'assignment_customer_visibility' <> '{}'::jsonb then
        perform private.save_organisation(p_id,proposed - 'assignment_customer_visibility');
      end if;
    when 'company_lms' then
      current_lms := private.company_lms_activation(p_id);
      if p_patch->'active' = 'true'::jsonb and proposed->'entitled' = 'false'::jsonb then
        raise invalid_parameter_value using message = 'Activation requires an enabled entitlement';
      end if;
      if changed ? 'entitled' then
        result := private.set_company_premium(p_id,(proposed->>'entitled')::boolean,
          (current_lms->>'version')::integer,native_request);
        if result->>'status' = 'conflict' then raise serialization_failure; end if;
        current_lms := private.company_lms_activation(p_id);
      end if;
      if changed ? 'delegated' then
        current_lms := private.set_company_lms_activation(p_id,'delegation',(proposed->>'delegated')::boolean,
          (current_lms->>'version')::integer);
      end if;
      if changed ? 'active' and (proposed->'active') is distinct from current_lms->'active' then
        current_lms := private.set_company_lms_activation(p_id,'activation',(proposed->>'active')::boolean,
          (current_lms->>'version')::integer);
      end if;
    when 'lecturer' then
      if changed - 'expertise_topic_ids' <> '{}'::jsonb then
        perform private.save_managed_profile(p_id,proposed - 'expertise_topic_ids',current_values - 'expertise_topic_ids');
      end if;
      if changed ? 'expertise_topic_ids' then
        next_topics := array(select distinct item::uuid from jsonb_array_elements_text(proposed->'expertise_topic_ids') item);
        for topic_id in select t.topic_id from public.lecturer_topics t
          where t.user_id = p_id and not t.topic_id = any(next_topics) order by t.topic_id
        loop
          perform private.set_lecturer_expertise(p_id,topic_id,false);
        end loop;
        for topic_id in select expected.id from unnest(next_topics) expected(id)
          where not exists (select from public.lecturer_topics t where t.user_id = p_id and t.topic_id = expected.id)
          order by expected.id
        loop
          perform private.set_lecturer_expertise(p_id,topic_id,true);
        end loop;
      end if;
    when 'course_template' then
      -- Add native optional settings only when submitted. This keeps the
      -- original owner and private budget intact during a text-only edit.
      foreach field in array array['owner_organisation_id','exam_required','planning_budget']
      loop
        if not (changed ? field) then proposed := proposed - field; end if;
      end loop;
      perform private.save_course_template(p_id,proposed);
    when 'course_run' then
      if changed - 'exam_required' <> '{}'::jsonb then
        select count(*),max(lifecycle_version) into offer_count,offer_version from public.jobs where course_run_id = p_id;
        if offer_count = 1 then
          proposed := proposed || jsonb_build_object('expected_job_version',offer_version,'job_request_id',native_request);
        end if;
        perform private.save_course_run(p_id,proposed - 'exam_required');
      end if;
      if changed ? 'exam_required' then
        perform private.set_course_exam_required(p_id,(proposed->>'exam_required')::boolean,
          coalesce((select version from private.course_exam_settings where run_id = p_id),0));
      end if;
    end case;
    insert into public.audit_events(actor_id,action,resource_id,details)
    values (actor,'catalogue.json.saved',p_id,jsonb_build_object('kind',p_kind,'fields',(
      select jsonb_agg(key order by key) from jsonb_object_keys(changed) key
    )));
  end if;
  insert into private.course_catalogue_json_receipts(actor_id,request_id,request_digest)
  values (actor,p_request_id,incoming_digest);
  return private.course_catalogue_json_read(p_kind,p_id);
end;
$$;

create function public.course_catalogue_json_read(p_kind text,p_id uuid) returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.course_catalogue_json_read(p_kind,p_id);
$$;
create function public.course_catalogue_json_apply(p_kind text,p_id uuid,p_revision text,p_patch jsonb,p_request_id uuid)
returns jsonb language sql volatile security invoker set search_path = '' as $$
  select private.course_catalogue_json_apply(p_kind,p_id,p_revision,p_patch,p_request_id);
$$;
revoke all on function private.require_catalogue_json_actor(),private.validate_catalogue_json_patch(jsonb),
  private.course_catalogue_json_read(text,uuid),public.course_catalogue_json_read(text,uuid),
  private.course_catalogue_json_apply(text,uuid,text,jsonb,uuid),public.course_catalogue_json_apply(text,uuid,text,jsonb,uuid)
from public,anon,authenticated,service_role;
grant execute on function private.course_catalogue_json_read(text,uuid),public.course_catalogue_json_read(text,uuid),
  private.course_catalogue_json_apply(text,uuid,text,jsonb,uuid),public.course_catalogue_json_apply(text,uuid,text,jsonb,uuid)
to authenticated;

notify pgrst,'reload schema';
commit;
