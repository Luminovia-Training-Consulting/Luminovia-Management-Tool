-- Route permanent JSON deletions through the same review, confirmation and
-- resumable operation as the authenticated Accounts gateway.
begin;

create function private.platform_json_deletion(
  p_action text, p_kind text, p_id uuid, p_revision text, p_values jsonb, p_request_id uuid
)
returns jsonb language plpgsql security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  acting_user uuid := auth.uid();
  native_kind text := case p_kind
    when 'company' then 'organisation'
    when 'company_contact' then 'organisation_contact'
    when 'course_template' then 'course_template'
    when 'course_run' then 'course_run'
    when 'job' then 'job'
    when 'calendar_personal' then 'personal_event'
    when 'calendar_availability' then 'availability'
    when 'calendar_global' then 'global_event'
  end;
  review jsonb;
  native_plan uuid;
  snapshot jsonb;
  fingerprint text;
  operation jsonb;
  operation_id uuid;
begin
  if acting_user is null or not private.actor_active() then raise insufficient_privilege; end if;
  if p_action is null or p_action not in ('preview_delete','delete','receipt')
    or native_kind is null or p_id is null or jsonb_typeof(p_values) is distinct from 'object'
    or (p_revision is not null and p_revision !~ '^[0-9a-f]{64}$')
    or (p_action <> 'preview_delete' and (p_request_id is null or p_revision is null)) then
    raise invalid_parameter_value using message = 'Invalid platform deletion command';
  end if;

  if p_action = 'receipt' then
    -- The dispatcher already checked exact request replay. Recheck the
    -- association and native authority before showing its latest public state.
    if p_values - 'operation_id' <> '{}'::jsonb
      or jsonb_typeof(p_values->'operation_id') is distinct from 'string'
      or not pg_input_is_valid(p_values->>'operation_id','uuid') then
      raise invalid_parameter_value using message = 'Invalid platform deletion receipt';
    end if;
    operation_id := (p_values->>'operation_id')::uuid;
    if not exists (select 1 from private.deletion_operations receipt
      where receipt.id = operation_id and receipt.actor_id = acting_user and receipt.request_id = p_request_id
        and receipt.kind = native_kind and receipt.target_id = p_id) then
      raise insufficient_privilege;
    end if;
    operation := private.deletion_status(operation_id);
    fingerprint := p_revision;
  else
    if p_action = 'preview_delete' and p_values <> '{}'::jsonb then
      raise invalid_parameter_value using message = 'Deletion preview accepts no values';
    end if;
    if p_action = 'delete' and p_values <> '{"confirmation":"DELETE"}'::jsonb then
      raise invalid_parameter_value using message = 'Explicit deletion confirmation required';
    end if;

    -- Hash the exact native scope, blockers and row hashes. A changed dependent
    -- row must fail comparison even when the displayed counts stay constant.
    review := private.deletion_preview(native_kind,p_id);
    native_plan := (review->>'plan_id')::uuid;
    select plan.snapshot into strict snapshot from private.deletion_plans plan
    where plan.id = native_plan and plan.actor_id = acting_user;
    fingerprint := encode(sha256(convert_to(snapshot::text,'UTF8')),'hex');
    if p_revision is not null and p_revision <> fingerprint then
      raise exception 'Deletion scope changed; preview again' using errcode = 'PT409';
    end if;
    if p_action = 'preview_delete' then
      -- Native preview stores a plan for normal confirmation. A JSON rehearsal
      -- only returns the fingerprint and redacted impact, so discard that plan.
      delete from private.deletion_plans plan where plan.id = native_plan and plan.actor_id = acting_user;
      return jsonb_build_object('id',p_id,'revision',fingerprint,'values',jsonb_build_object(
        'kind',native_kind,'label',review->'label','counts',review->'counts','blockers',review->'blockers',
        'can_confirm',review->'can_confirm','requires_confirmation',true
      ));
    end if;

    -- The native transaction alone installs fences, checks protected rows and
    -- records the operation. Byte and Auth removal remain in its worker.
    operation := private.deletion_confirm(native_plan,p_request_id,'DELETE');
  end if;
  return jsonb_build_object('id',p_id,'revision',fingerprint,'values',jsonb_build_object(
    'id',operation->'id','kind',operation->'kind','operation_id',operation->'operation_id','status',operation->'status'
  ));
end;
$$;

revoke all on function private.platform_json_deletion(text,text,uuid,text,jsonb,uuid)
from public,anon,authenticated,service_role;

-- Adapt each operation in an atomic platform plan to the native calendar
-- commands. Personal scopes keep their owner filter even for administrators.
create function private.platform_json_calendar(
  p_action text, p_kind text, p_id uuid, p_revision text, p_values jsonb, p_request_id uuid
)
returns jsonb language plpgsql security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  scope text := case p_kind
    when 'calendar_personal' then 'personal'
    when 'calendar_availability' then 'availability'
    when 'calendar_global' then 'global'
  end;
  actor_id uuid := auth.uid();
  snapshot jsonb;
  row_data jsonb;
  event_version integer;
  state jsonb := '{}'::jsonb;
  window_start text;
  window_end text;
  item jsonb;
  result jsonb;
begin
  if scope is null or p_action is null or p_action not in ('read','create','update','archive')
    or jsonb_typeof(p_values) is distinct from 'object' then
    raise invalid_parameter_value using message = 'Invalid platform calendar command';
  end if;
  perform private.require_json_calendar_scope(scope);

  if p_action = 'read' then
    if p_revision is not null then raise invalid_parameter_value using message = 'Calendar reads accept no revision'; end if;
    if p_id is null then
      window_start := p_values->>'from';
      window_end := p_values->>'to';
      if p_values - array['from','to'] <> '{}'::jsonb
        or jsonb_typeof(p_values->'from') is distinct from 'string' or jsonb_typeof(p_values->'to') is distinct from 'string'
        or window_start !~ '(Z|[+-][0-9]{2}:[0-9]{2})$' or window_end !~ '(Z|[+-][0-9]{2}:[0-9]{2})$'
        or not pg_input_is_valid(window_start,'timestamptz') or not pg_input_is_valid(window_end,'timestamptz') then
        raise invalid_parameter_value using message = 'Calendar range requires from and to with explicit offsets';
      end if;
      snapshot := private.json_calendar_snapshot(scope,window_start::timestamptz,window_end::timestamptz);
      return jsonb_build_object('values',jsonb_build_object('items',(
        select coalesce(jsonb_agg(jsonb_build_object('id',entry->'id','revision',entry->>'version',
          'values',entry - array['id','version']) order by position),'[]'::jsonb)
        from jsonb_array_elements(snapshot->'items') with ordinality as items(entry,position)
      )));
    end if;
    if p_values <> '{}'::jsonb then raise invalid_parameter_value using message = 'Calendar entry reads accept no values'; end if;

    if scope = 'personal' then
      select to_jsonb(event),event.edit_version into row_data,event_version from public.personal_events event
      where event.id = p_id and event.user_id = actor_id;
    elsif scope = 'availability' then
      select to_jsonb(event),event.version into row_data,event_version from public.lecturer_availability event
      where event.id = p_id and event.user_id = actor_id;
    else
      select to_jsonb(event),event.version,jsonb_build_object('published',event.published,'archived',event.archived_at is not null)
      into row_data,event_version,state from public.global_events event where event.id = p_id;
    end if;
    if not found then raise insufficient_privilege using message = 'Calendar entry unavailable'; end if;
    return jsonb_build_object('id',p_id,'revision',event_version::text,
      'values',private.calendar_json_editable_values(scope,row_data) || state);
  end if;

  if p_request_id is null then raise invalid_parameter_value using message = 'Calendar writes need a request ID'; end if;
  if p_action = 'create' then
    if p_id is not null or p_revision is not null then
      raise invalid_parameter_value using message = 'New calendar entries cannot include an ID or revision';
    end if;
    item := jsonb_build_object('action','create','values',p_values);
  else
    if p_id is null or p_revision is null or p_revision !~ '^[1-9][0-9]{0,9}$'
      or not pg_input_is_valid(p_revision,'integer') then
      raise invalid_parameter_value using message = 'Changing a calendar entry requires its current revision';
    end if;
    item := jsonb_build_object('action',p_action,'id',p_id,'expected_version',p_revision::integer);
    if p_action = 'update' then
      item := item || jsonb_build_object('values',p_values);
    elsif scope <> 'global' or p_values <> '{}'::jsonb then
      raise invalid_parameter_value using message = 'Only global calendar events support archive';
    end if;
  end if;

  result := private.apply_json_calendar_commands(p_request_id,jsonb_build_object(
    'format','luminovia.calendar.commands','version',1,'scope',scope,'operations',jsonb_build_array(item)
  ))->'results'->0;
  return jsonb_build_object('id',result->'id','revision',result->>'version');
end;
$$;

revoke all on function private.platform_json_calendar(text,text,uuid,text,jsonb,uuid)
from public,anon,authenticated,service_role;

commit;
