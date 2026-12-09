begin;

-- Store only the input digest and structural acknowledgements. In particular,
-- private read projections are never copied into retry history.
create table private.platform_json_plan_receipts (
  actor_id uuid not null references public.profiles(id) on delete cascade,
  request_id uuid not null,
  request_digest bytea not null check (octet_length(request_digest) = 32),
  operation_receipts jsonb not null check (jsonb_typeof(operation_receipts) = 'array'),
  primary key (actor_id, request_id)
);
alter table private.platform_json_plan_receipts enable row level security;
revoke all on private.platform_json_plan_receipts from public, anon, authenticated, service_role;

alter function private.deletion_scope(text, uuid) rename to deletion_scope_before_platform_json_plan;
create function private.deletion_scope(p_kind text, p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  scope jsonb := private.deletion_scope_before_platform_json_plan(p_kind, p_id);
begin
  if p_kind = 'account' then
    scope := private.deletion_add_scope(scope, 'private.platform_json_plan_receipts',
      format('x.actor_id=%L::uuid', p_id));
  end if;
  return scope;
end;
$$;
revoke all on function private.deletion_scope(text, uuid),
  private.deletion_scope_before_platform_json_plan(text, uuid)
  from public, anon, authenticated, service_role;
create trigger permanent_deletion_fence before insert or update or delete
  on private.platform_json_plan_receipts for each row execute function private.guard_permanent_deletion();

-- The registry is deliberately closed. These names select fixed functions;
-- supplied values never become SQL identifiers or executable text.
create function private.platform_json_family(p_kind text) returns text
language sql immutable set search_path = '' as $$
  select case
    when p_kind in ('job', 'course_template', 'course_run', 'company', 'company_lms', 'lecturer') then 'catalogue'
    when p_kind in ('company_class', 'company_contact', 'learning_program') then 'learning'
    when p_kind in ('calendar_personal', 'calendar_availability', 'calendar_global') then 'calendar'
    when p_kind in ('assignment_customer_visibility', 'chat_retention', 'lecturer_compensation_policy',
      'notification_channels', 'job_publication_window', 'course_chat_protection', 'taxonomy_topic',
      'announcement_draft') then 'settings'
  end
$$;

-- Validate the common envelope up front. Native handlers still decide which
-- resource actions, revisions, field names and values are valid for that actor.
create function private.validate_platform_json_plan(p_document jsonb, p_apply boolean) returns boolean
language plpgsql immutable set search_path = '' as $$
declare
  operation jsonb;
  operation_key text;
  operation_kind text;
  operation_action text;
  operation_count integer;
  keys text[] := '{}';
  has_writes boolean := false;
begin
  if p_apply is null or jsonb_typeof(p_document) is distinct from 'object'
    or octet_length(p_document::text) > 524288
    or p_document - array['format', 'version', 'operations'] <> '{}'::jsonb
    or p_document->'format' is distinct from '"luminovia.platform.plan"'::jsonb
    or p_document->'version' is distinct from '1'::jsonb
    or jsonb_typeof(p_document->'operations') is distinct from 'array' then
    raise invalid_parameter_value using message = 'Invalid platform JSON plan envelope';
  end if;
  operation_count := jsonb_array_length(p_document->'operations');
  if operation_count not between 1 and 25 then
    raise invalid_parameter_value using message = 'A platform JSON plan needs 1 to 25 operations';
  end if;

  for operation in select value from jsonb_array_elements(p_document->'operations') loop
    operation_key := operation->>'key';
    operation_kind := operation->>'kind';
    operation_action := operation->>'action';
    if jsonb_typeof(operation) is distinct from 'object'
      or operation - array['key', 'kind', 'action', 'id', 'revision', 'values'] <> '{}'::jsonb
      or jsonb_typeof(operation->'key') is distinct from 'string'
      or operation_key !~ '^[A-Za-z][A-Za-z0-9_-]{0,63}$' or operation_key = any(keys)
      or jsonb_typeof(operation->'kind') is distinct from 'string'
      or private.platform_json_family(operation_kind) is null
      or jsonb_typeof(operation->'action') is distinct from 'string'
      or operation_action not in ('read', 'create', 'update', 'archive', 'delete')
      or (operation ? 'id' and (jsonb_typeof(operation->'id') is distinct from 'string'
        or operation->>'id' !~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'))
      or (operation ? 'revision' and (jsonb_typeof(operation->'revision') is distinct from 'string'
        or btrim(operation->>'revision') = '' or length(operation->>'revision') > 128))
      or (operation ? 'values' and jsonb_typeof(operation->'values') is distinct from 'object') then
      raise invalid_parameter_value using message = 'Invalid platform JSON operation';
    end if;

    if (operation_action = 'create' and operation ?| array['id', 'revision'])
      or (operation_action = 'read' and operation ? 'revision')
      or ((operation_action in ('update', 'archive') or (p_apply and operation_action = 'delete'))
        and not operation ? 'revision')
      or (operation_action <> 'create' and not operation ? 'id' and not (
        (operation_action in ('read', 'update') and operation_kind in ('assignment_customer_visibility',
          'chat_retention', 'lecturer_compensation_policy', 'notification_channels', 'course_chat_protection'))
        or (operation_action = 'read' and private.platform_json_family(operation_kind) = 'calendar')))
      or (operation_action = 'delete' and (operation_count <> 1 or operation_kind not in (
        'company', 'company_contact', 'course_template', 'course_run', 'job',
        'calendar_personal', 'calendar_availability', 'calendar_global'))) then
      raise invalid_parameter_value using message = 'A platform JSON operation has an invalid target or revision';
    end if;

    keys := array_append(keys, operation_key);
    has_writes := has_writes or operation_action <> 'read';
  end loop;
  return has_writes;
end;
$$;

-- A reference substitutes only the generated UUID of an earlier create.
-- This allows a newly created company to be used in a later operation while
-- preserving the latter resource's native field checks and access rules.
create function private.platform_json_resolve(p_value jsonb, p_created jsonb, p_depth integer) returns jsonb
language plpgsql immutable set search_path = '' as $$
declare
  reference text;
  resolved jsonb;
begin
  if p_depth > 32 then
    raise invalid_parameter_value using message = 'Platform JSON values are too deeply nested';
  end if;

  if jsonb_typeof(p_value) = 'object' then
    if p_value ? '$ref' then
      reference := p_value->>'$ref';
      if jsonb_typeof(p_value->'$ref') is distinct from 'string'
        or p_value - '$ref' <> '{}'::jsonb or not p_created ? reference then
        raise invalid_parameter_value using message = 'A platform JSON reference must name an earlier create';
      end if;
      return p_created->reference;
    end if;
    select coalesce(jsonb_object_agg(key, private.platform_json_resolve(value, p_created, p_depth + 1)), '{}')
      into resolved from jsonb_each(p_value);
    return resolved;
  elsif jsonb_typeof(p_value) = 'array' then
    select coalesce(jsonb_agg(private.platform_json_resolve(value, p_created, p_depth + 1) order by position), '[]')
      into resolved from jsonb_array_elements(p_value) with ordinality item(value, position);
    return resolved;
  end if;
  return p_value;
end;
$$;

-- Execute one ordered plan, or replay its structural acknowledgements. Reads
-- always go through live native authorization. A deletion receipt likewise
-- goes back through the native operation permission and status check.
create function private.run_platform_json_plan(
  p_operations jsonb, p_actor uuid, p_request_id uuid, p_apply boolean, p_receipts jsonb
) returns jsonb language plpgsql set search_path = '' as $$
declare
  step record;
  operation_key text;
  operation_kind text;
  operation_action text;
  target_id uuid;
  target_revision text;
  raw_values jsonb;
  operation_values jsonb;
  operation_request uuid;
  native_result jsonb;
  public_result jsonb;
  structural_receipt jsonb;
  results jsonb := '[]';
  receipts jsonb := '[]';
  created jsonb := '{}';
  created_course_revisions jsonb := '{}';
begin
  for step in select value as operation, (position - 1)::integer as receipt_index
    from jsonb_array_elements(p_operations) with ordinality item(value, position) order by position
  loop
    operation_key := step.operation->>'key';
    operation_kind := step.operation->>'kind';
    operation_action := step.operation->>'action';
    target_id := (step.operation->>'id')::uuid;
    target_revision := step.operation->>'revision';
    raw_values := coalesce(step.operation->'values', '{}');
    operation_values := private.platform_json_resolve(raw_values, created, 0);
    if operation_action = 'create' and operation_kind = 'job' and raw_values->'run_id' ? '$ref' then
      -- A link to a run created in this plan already has a reviewed revision:
      -- the native receipt from the preceding create in this transaction.
      if raw_values ? 'run_revision' or not created_course_revisions ? (raw_values->'run_id'->>'$ref') then
        raise invalid_parameter_value using message = 'A linked job must reference an earlier course run create';
      end if;
      operation_values := operation_values || jsonb_build_object('run_revision',
        created_course_revisions->(raw_values->'run_id'->>'$ref'));
    end if;
    operation_request := left(encode(sha256(convert_to(
      'platform-json-plan-operation:' || p_actor || ':' || p_request_id || ':' || operation_key, 'UTF8')), 'hex'), 32)::uuid;
    structural_receipt := null;

    if operation_action = 'delete' then
      if p_receipts is not null then
        native_result := private.platform_json_deletion('receipt', operation_kind, target_id, target_revision,
          jsonb_build_object('operation_id', p_receipts->step.receipt_index->>'operation_id'), operation_request);
      else
        native_result := private.platform_json_deletion(case when p_apply then 'delete' else 'preview_delete' end,
          operation_kind, target_id, target_revision, operation_values, operation_request);
      end if;
    elsif p_receipts is not null and operation_action <> 'read' then
      native_result := p_receipts->step.receipt_index;
    else
      case private.platform_json_family(operation_kind)
        when 'catalogue' then native_result := private.platform_json_catalogue(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);
        when 'learning' then native_result := private.platform_json_learning(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);
        when 'calendar' then native_result := private.platform_json_calendar(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);
        when 'settings' then native_result := private.platform_json_settings(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);
      end case;
    end if;

    if jsonb_typeof(native_result) is distinct from 'object' then
      raise internal_error using message = 'Invalid platform JSON native result';
    end if;
    public_result := jsonb_strip_nulls(jsonb_build_object('id', native_result->'id', 'revision', native_result->'revision'));
    if operation_action = 'create' then
      if jsonb_typeof(native_result->'id') is distinct from 'string' then
        raise internal_error using message = 'A platform JSON create did not return an ID';
      end if;
      created := created || jsonb_build_object(operation_key, (native_result->>'id')::uuid);
      if operation_kind = 'course_run' then
        created_course_revisions := created_course_revisions || jsonb_build_object(operation_key, native_result->'revision');
      end if;
    end if;
    if p_apply and operation_action <> 'read' then
      structural_receipt := public_result;
      if operation_action = 'delete' then
        if jsonb_typeof(native_result->'values'->'operation_id') is distinct from 'string' then
          raise internal_error using message = 'The platform JSON deletion did not return an operation ID';
        end if;
        structural_receipt := structural_receipt || jsonb_build_object('operation_id',
          (native_result->'values'->>'operation_id')::uuid);
      end if;
    end if;
    if (not p_apply or operation_action in ('read', 'delete')) and native_result ? 'values' then
      public_result := public_result || jsonb_build_object('values', native_result->'values');
    end if;
    if operation_action = 'read' and native_result ? 'editable' then
      public_result := public_result || jsonb_build_object('editable', native_result->'editable');
    end if;
    results := results || jsonb_build_array(public_result || jsonb_build_object(
      'key', operation_key, 'kind', operation_kind, 'action', operation_action));
    receipts := receipts || jsonb_build_array(structural_receipt);
  end loop;
  return jsonb_build_object('results', results, 'receipts', receipts);
exception when others then
  if operation_key is null then raise; end if;
  -- The validated operation key identifies a failing step in the editor.
  -- Keep the native error code and message without echoing submitted values.
  raise exception using errcode = sqlstate, message = sqlerrm, detail = 'platform-operation:' || operation_key;
end;
$$;

-- Only active internal staff use the plan entry point. Mutations serialize on
-- actor/request, then follow each native handler's normal data lock order.
-- On rehearsal, PostgreSQL rolls back the successful block before returning
-- its PL/pgSQL result variable. A native error still aborts the whole plan.
create function private.platform_json_plan(p_document jsonb, p_request_id uuid, p_apply boolean) returns jsonb
language plpgsql security definer set search_path = '' set timezone = 'UTC' as $$
declare
  actor uuid := auth.uid();
  has_writes boolean;
  request_digest bytea;
  prior private.platform_json_plan_receipts;
  result jsonb;
  rehearsal_finished boolean := false;
begin
  if actor is null or (select edition from private.installation_identity) is distinct from 'internal'
    or not private.has_role(array['owner', 'admin', 'management']) then
    raise insufficient_privilege;
  end if;
  if p_request_id is null then
    raise invalid_parameter_value using message = 'A platform JSON plan request ID is required';
  end if;
  has_writes := private.validate_platform_json_plan(p_document, p_apply);

  if p_apply then
    perform pg_advisory_xact_lock(hashtextextended('platform-json-plan:' || actor || ':' || p_request_id, 0));
    if not private.has_role(array['owner', 'admin', 'management']) then raise insufficient_privilege; end if;
    request_digest := sha256(convert_to(p_document::text, 'UTF8'));
    select * into prior from private.platform_json_plan_receipts receipt
      where receipt.actor_id = actor and receipt.request_id = p_request_id;
    if found and prior.request_digest is distinct from request_digest then
      raise invalid_parameter_value using message = 'This platform JSON request ID was already used for a different plan';
    end if;
    result := private.run_platform_json_plan(p_document->'operations', actor, p_request_id, true, prior.operation_receipts);
    if has_writes and prior.actor_id is null then
      if not private.has_role(array['owner', 'admin', 'management']) then raise insufficient_privilege; end if;
      insert into private.platform_json_plan_receipts(actor_id, request_id, request_digest, operation_receipts)
        values (actor, p_request_id, request_digest, result->'receipts');
    end if;
  else
    begin
      result := private.run_platform_json_plan(p_document->'operations', actor, p_request_id, false, null);
      rehearsal_finished := true;
      raise sqlstate 'PZ004';
    exception when sqlstate 'PZ004' then
      if not rehearsal_finished then raise; end if;
    end;
  end if;

  return jsonb_build_object('format', 'luminovia.platform.result', 'version', 1,
    'applied', p_apply, 'results', result->'results');
end;
$$;

create function public.platform_json_plan(p_document jsonb, p_request_id uuid, p_apply boolean) returns jsonb
language sql security invoker set search_path = '' as $$
  select private.platform_json_plan(p_document, p_request_id, p_apply)
$$;

revoke all on function private.platform_json_family(text), private.validate_platform_json_plan(jsonb, boolean),
  private.platform_json_resolve(jsonb, jsonb, integer), private.run_platform_json_plan(jsonb, uuid, uuid, boolean, jsonb),
  private.platform_json_plan(jsonb, uuid, boolean), public.platform_json_plan(jsonb, uuid, boolean)
  from public, anon, authenticated, service_role;
grant execute on function private.platform_json_plan(jsonb, uuid, boolean), public.platform_json_plan(jsonb, uuid, boolean)
  to authenticated;

notify pgrst, 'reload schema';
commit;
