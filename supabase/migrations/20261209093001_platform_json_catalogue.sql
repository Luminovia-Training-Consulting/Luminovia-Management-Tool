begin;

-- A course revision used to create an offer must also cover the native
-- source fields copied from its template and company, not just course dates.
do $migration$
declare
  definition text := pg_get_functiondef('private.course_catalogue_json_read(text,uuid)'::regprocedure);
  anchor constant text := 'dependencies := jsonb_build_object(''offers'',offers,''exam_version'',coalesce(exam.version,0));';
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the current catalogue course revision';
  end if;
  execute replace(definition,anchor,anchor || $source$
    if private.has_permission('jobs.manage') and run.archived_at is null
      and exists (select from public.course_templates where id = run.template_id and archived_at is null)
      and (run.organisation_id is null or exists (
        select from public.organisations where id = run.organisation_id and archived_at is null
      )) then
      dependencies := dependencies || jsonb_build_object('offer_source_revision',
        private.course_run_job_defaults(p_id)->'source_revision');
    end if;$source$);
end;
$migration$;

-- Follow the native creator's advisory, course, template and company lock
-- order, then compare the revision the caller actually reviewed. Reuse the
-- interval and pricing checks without accepting course or attachment input.
create function private.platform_json_linked_offer(
  p_run uuid,p_company uuid,p_revision text,p_offer jsonb,p_request uuid,p_publish boolean
) returns uuid
language plpgsql volatile security invoker set search_path = '' as $$
declare
  run public.course_runs%rowtype;
  topics uuid[];
begin
  if not private.job_direct_edit_allowed() or not private.has_permission('courses.manage') then
    raise insufficient_privilege;
  end if;
  if coalesce(p_revision,'') !~ '^[0-9a-f]{64}$' or jsonb_typeof(p_offer) is distinct from 'object'
    or p_offer->'linked_course' is distinct from 'true'::jsonb then
    raise invalid_parameter_value using message = 'A linked offer requires a reviewed course revision';
  end if;
  perform pg_advisory_xact_lock(hashtextextended('client-request:' || auth.uid()::text,0));
  select * into run from public.course_runs where id = p_run and organisation_id = p_company
    and archived_at is null for update;
  if not found then raise insufficient_privilege using message = 'Active company course unavailable'; end if;
  perform 1 from public.course_templates where id = run.template_id and archived_at is null for share;
  if not found then raise invalid_parameter_value using message = 'Active course template unavailable'; end if;
  perform private.lock_job_company(p_company);
  if (private.course_catalogue_json_read('course_run',p_run)->>'revision') is distinct from p_revision then
    raise exception 'Course offer source changed; review the current course' using errcode = 'PT409';
  end if;
  if exists (select from public.jobs where course_run_id = p_run and status in ('draft','published','filled')) then
    raise exception 'Course already has an active offer' using errcode = 'PT409';
  end if;
  if p_offer ? 'topics' then topics := private.course_json_topic_ids(p_offer->'topics'); end if;
  return private.create_course_json_offer(p_company,p_run,p_offer,null,topics,p_request,p_publish);
end;
$$;
revoke all on function private.platform_json_linked_offer(uuid,uuid,text,jsonb,uuid,boolean)
  from public,anon,authenticated,service_role;

-- Route one reviewed platform-plan operation through the existing registry
-- and lifecycle commands. The private dispatcher owns the encompassing plan
-- transaction and receipt. No Auth or Storage requests originate here.
create function private.platform_json_catalogue(
  p_action text,p_kind text,p_id uuid,p_revision text,p_values jsonb,p_request_id uuid
) returns jsonb
language plpgsql volatile security definer set search_path = '' as $$
declare
  target uuid := p_id;
  values_json jsonb := coalesce(p_values,'{}'::jsonb);
  snapshot jsonb;
  job_values jsonb;
  revision_number integer;
  allowed text[];
  policy jsonb;
  course_package jsonb;
  desired_publish boolean;
  actor uuid := auth.uid();
  uuid_pattern constant text := '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$';
begin
  perform private.require_catalogue_json_actor();
  if p_kind is null or p_kind not in ('company','company_lms','lecturer','course_template','course_run','job')
      or p_action is null or p_action not in ('read','create','update','archive')
      or jsonb_typeof(values_json) is distinct from 'object' or octet_length(values_json::text) > 196608 then
    raise invalid_parameter_value using message = 'Invalid platform catalogue operation';
  end if;
  if p_action = 'read' then
    if target is null or p_revision is not null or values_json <> '{}'::jsonb then
      raise invalid_parameter_value using message = 'Catalogue reads require exactly one resource ID';
    end if;
  elsif p_request_id is null or (p_action = 'create' and (target is not null or p_revision is not null))
      or (p_action <> 'create' and (target is null or p_revision is null)) then
    raise invalid_parameter_value using message = 'Catalogue mutations require a reviewed target and revision';
  end if;

  if p_action = 'create' then
    -- Pin the initiating staff identity through the write. Existing role
    -- mutations lock this profile before replacing its live role rows.
    perform 1 from public.profiles where id = actor and active for share;
    if not found then raise insufficient_privilege; end if;
    perform private.require_catalogue_json_actor();
    -- Keep IDs, authorship, publication and archival outside the create forms.
    case p_kind
    when 'company' then
      if not private.has_permission('organisations.manage') then raise insufficient_privilege; end if;
      allowed := array['name','country','time_zone','industry','city','tags','private_notes','assignment_customer_visibility'];
      if not (values_json ? 'name') then raise invalid_parameter_value; end if;
    when 'course_template' then
      if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
      allowed := array['title','description','syllabus','prerequisites','topic_ids','owner_organisation_id','exam_required','planning_budget'];
      if not (values_json ? 'title') then raise invalid_parameter_value; end if;
    when 'course_run' then
      if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
      allowed := array['template_id','organisation_id','time_zone','delivery_type','venue','teaching_language','sessions','exam_required'];
      if not (values_json ?& array['template_id','sessions']) then raise invalid_parameter_value; end if;
    when 'job' then
      if not private.job_direct_edit_allowed() then raise insufficient_privilege; end if;
      if values_json ? 'run_id' then
        allowed := array['organisation_id','publish','run_id','run_revision','offer'];
        if not (values_json ?& array['organisation_id','run_revision','offer']) then raise invalid_parameter_value; end if;
      else
        allowed := array['organisation_id','publish','package'];
        if not (values_json ?& array['organisation_id','package']) then raise invalid_parameter_value; end if;
      end if;
    else
      raise invalid_parameter_value using message = 'This resource cannot be created through a platform plan';
    end case;
    if values_json - allowed <> '{}'::jsonb then
      raise invalid_parameter_value using message = 'Unsupported catalogue creation field';
    end if;
    if p_kind <> 'job' then perform private.validate_catalogue_json_patch(values_json); end if;

    case p_kind
    when 'company' then
      target := private.save_organisation(null,values_json - 'assignment_customer_visibility');
      if values_json ? 'assignment_customer_visibility' then
        policy := values_json->'assignment_customer_visibility';
        perform private.save_organisation_assignment_customer_settings(target,policy->>'mode',
          (policy->>'lead_hours')::integer,0);
      end if;
    when 'course_template' then
      if values_json->>'owner_organisation_id' is not null then
        perform private.lock_job_company((values_json->>'owner_organisation_id')::uuid);
      end if;
      target := private.save_course_template(null,values_json);
    when 'course_run' then
      if values_json->>'organisation_id' is not null then
        perform private.lock_job_company((values_json->>'organisation_id')::uuid);
      end if;
      perform 1 from public.course_templates where id = (values_json->>'template_id')::uuid
        and archived_at is null for share;
      if not found then raise invalid_parameter_value using message = 'Choose an active course template'; end if;
      target := private.save_course_run(null,values_json || '{"published":false,"archived":false}'::jsonb);
    when 'job' then
      if jsonb_typeof(values_json->'organisation_id') is distinct from 'string'
          or (values_json->>'organisation_id') !~* uuid_pattern
          or (values_json ? 'publish' and jsonb_typeof(values_json->'publish') is distinct from 'boolean') then
        raise invalid_parameter_value using message = 'Enter a destination company and a publication choice';
      end if;
      desired_publish := coalesce((values_json->>'publish')::boolean,false);
      if values_json ? 'run_id' then
        if jsonb_typeof(values_json->'run_id') is distinct from 'string'
            or (values_json->>'run_id') !~* uuid_pattern
            or jsonb_typeof(values_json->'run_revision') is distinct from 'string' then
          raise invalid_parameter_value using message = 'Enter a reviewed course ID and revision';
        end if;
        target := private.platform_json_linked_offer((values_json->>'run_id')::uuid,
          (values_json->>'organisation_id')::uuid,values_json->>'run_revision',values_json->'offer',p_request_id,desired_publish);
      else
        course_package := values_json->'package';
        if jsonb_typeof(course_package) is distinct from 'object'
            or jsonb_typeof(course_package->'offer') is distinct from 'object' then
          raise invalid_parameter_value using message = 'Enter a complete reviewed offer package';
        end if;
        snapshot := private.import_course_json(p_request_id,(values_json->>'organisation_id')::uuid,
          course_package,desired_publish);
        target := (snapshot->>'job_id')::uuid;
      end if;
    end case;
  elsif p_action in ('archive','update') then
    if p_action = 'archive' and p_kind not in ('company','course_template','course_run','job') then
      raise invalid_parameter_value using message = 'This resource has no native archive operation';
    end if;
    if p_kind = 'job' then
      if p_revision !~ '^[1-9][0-9]{0,9}$' or p_revision::numeric > 2147483647 then
        raise invalid_parameter_value using message = 'Expected a job lifecycle revision';
      end if;
      revision_number := p_revision::integer;
      if values_json ? 'reason' and jsonb_typeof(values_json->'reason') not in ('string','null') then
        raise invalid_parameter_value using message = 'Invalid lifecycle change reason';
      end if;
      if p_action = 'archive' then
        if values_json - 'reason' <> '{}'::jsonb then raise invalid_parameter_value; end if;
        job_values := '{"status":"archived"}'::jsonb;
      else
        job_values := values_json - 'reason';
        if job_values = '{}'::jsonb then raise invalid_parameter_value; end if;
      end if;
      perform private.apply_job_direct_edit(target,revision_number,p_request_id,job_values,values_json->>'reason');
    else
      if p_action = 'archive' then
        if values_json <> '{}'::jsonb then raise invalid_parameter_value; end if;
        values_json := '{"archived":true}'::jsonb;
      end if;
      snapshot := private.course_catalogue_json_apply(p_kind,target,p_revision,values_json,p_request_id);
    end if;
  end if;

  if p_kind = 'job' then
    snapshot := private.job_direct_edit_snapshot(target);
    return jsonb_build_object('id',target,'revision',snapshot->>'version','values',snapshot->'fields',
      'editable',(select coalesce(jsonb_agg(field order by field),'[]'::jsonb)
        from jsonb_object_keys(snapshot->'fields') as fields(field)
        where field <> 'status'
          and (snapshot->>'assignment_id' is null or field not in ('currency','time_zone','delivery_type','requires_contract','topic_ids'))
          and (field not in ('amount','total_amount') or snapshot->'can_edit_compensation' = 'true'::jsonb)
          and (field not in ('gross_amount','gross_total_amount') or snapshot->'can_edit_gross' = 'true'::jsonb)
          and (field not in ('rate_unit','currency') or snapshot->'can_edit_compensation' = 'true'::jsonb
            or snapshot->'can_edit_gross' = 'true'::jsonb)));
  end if;
  if p_action in ('read','create') then snapshot := private.course_catalogue_json_read(p_kind,target); end if;
  return snapshot - 'kind';
end;
$$;
revoke all on function private.platform_json_catalogue(text,text,uuid,text,jsonb,uuid)
  from public,anon,authenticated,service_role;

commit;
