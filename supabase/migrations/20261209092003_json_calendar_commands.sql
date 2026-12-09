begin;

-- Keep a revision for direct calendar writes, normal imports, recurring events
-- and JSON commands. The revision is server owned and cannot be supplied on save.
alter table public.personal_events
  add column edit_version integer not null default 1 check (edit_version > 0);

create function private.bump_personal_event_edit_version() returns trigger
language plpgsql set search_path = '' as $$
begin
  new.edit_version := old.edit_version + 1;
  return new;
end;
$$;
create trigger personal_event_edit_version before update on public.personal_events
  for each row execute function private.bump_personal_event_edit_version();

-- Store only the input digest and non-content results so losing a response does
-- not duplicate writes or create a second copy of somebody's private notes.
create table private.calendar_json_command_receipts (
  actor_id uuid not null references public.profiles(id) on delete cascade,
  request_id uuid not null,
  request_digest bytea not null check (octet_length(request_digest) = 32),
  result jsonb not null,
  primary key (actor_id,request_id)
);
alter table private.calendar_json_command_receipts enable row level security;
revoke all on private.calendar_json_command_receipts from public,anon,authenticated,service_role;

alter function private.deletion_scope(text,uuid) rename to deletion_scope_before_calendar_json;
create function private.deletion_scope(p_kind text,p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  scope jsonb := private.deletion_scope_before_calendar_json(p_kind,p_id);
begin
  if p_kind = 'account' then
    scope := private.deletion_add_scope(scope,'private.calendar_json_command_receipts',
      format('x.actor_id=%L::uuid',p_id));
  end if;
  return scope;
end;
$$;
create trigger permanent_deletion_fence before insert or update or delete
  on private.calendar_json_command_receipts for each row execute function private.guard_permanent_deletion();

-- Each scope matches the native feature's permissions. Even managers see only
-- their own appointments and their own availability notes.
create function private.require_json_calendar_scope(p_scope text) returns void
language plpgsql stable set search_path = '' as $$
begin
  if not private.actor_active() then raise insufficient_privilege; end if;
  if p_scope is null or p_scope not in ('personal','availability','global') then
    raise invalid_parameter_value using message = 'Unknown calendar scope';
  end if;
  if (p_scope = 'availability' and not private.profile_staff(auth.uid()))
    or (p_scope = 'global' and not private.has_permission('courses.manage')) then
    raise insufficient_privilege using message = 'Calendar scope unavailable';
  end if;
end;
$$;

-- Explicitly list portable values. Owners, invitation recipients, raw series
-- identifiers, import identities and management metadata stay in their normal features.
create function private.calendar_json_editable_values(p_scope text,p_row jsonb) returns jsonb
language sql immutable set search_path = '' as $$
  select jsonb_build_object('starts_at',p_row->'starts_at','ends_at',p_row->'ends_at','time_zone',p_row->'time_zone')
  || case p_scope
    when 'personal' then jsonb_build_object('title',p_row->'title','description',p_row->'description',
      'meeting_url',p_row->'meeting_url')
    when 'availability' then jsonb_build_object('kind',p_row->'kind','notes',p_row->'notes',
      'share_with_management',p_row->'share_with_management')
    when 'global' then jsonb_build_object('title',p_row->'title','description',p_row->'description',
      'link_url',p_row->'link_url')
  end;
$$;

create function private.json_calendar_snapshot(p_scope text,p_from timestamptz,p_to timestamptz) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  items jsonb;
begin
  perform private.require_json_calendar_scope(p_scope);
  perform private.validate_availability_range(p_from,p_to,93);

  if p_scope = 'personal' then
    select coalesce(jsonb_agg(private.calendar_json_editable_values(p_scope,to_jsonb(event))
      || jsonb_build_object('id',event.id,'version',event.edit_version) order by event.starts_at,event.id),'[]'::jsonb)
    into items from (
      select * from public.personal_events
      where user_id = actor and starts_at < p_to and ends_at > p_from
      order by starts_at,id limit 501
    ) event;
  elsif p_scope = 'availability' then
    select coalesce(jsonb_agg(private.calendar_json_editable_values(p_scope,to_jsonb(event))
      || jsonb_build_object('id',event.id,'version',event.version) order by event.starts_at,event.id),'[]'::jsonb)
    into items from (
      select * from public.lecturer_availability
      where user_id = actor and starts_at < p_to and ends_at > p_from
      order by starts_at,id limit 501
    ) event;
  else
    select coalesce(jsonb_agg(private.calendar_json_editable_values(p_scope,to_jsonb(event))
      || jsonb_build_object('id',event.id,'version',event.version,
        'published',event.published,'archived',event.archived_at is not null) order by event.starts_at,event.id),'[]'::jsonb)
    into items from (
      select * from public.global_events
      where starts_at < p_to and ends_at > p_from
      order by starts_at,id limit 501
    ) event;
  end if;
  if jsonb_array_length(items) > 500 then
    raise invalid_parameter_value using message = 'Calendar range exceeds 500 entries';
  end if;
  return jsonb_build_object('format','luminovia.calendar.snapshot','version',1,'scope',p_scope,'items',items);
end;
$$;

create function private.apply_json_calendar_commands(p_request_id uuid,p_payload jsonb) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  scope text := p_payload->>'scope';
  operations jsonb := p_payload->'operations';
  entry jsonb;
  action text;
  changes jsonb;
  values_to_save jsonb;
  allowed_fields text[];
  event_id uuid;
  expected_version integer;
  event_version integer;
  event_starts timestamptz;
  event_ends timestamptz;
  personal public.personal_events;
  availability public.lecturer_availability;
  global_event public.global_events;
  managed_event jsonb;
  request_hash bytea;
  receipt private.calendar_json_command_receipts;
  position integer := 0;
  results jsonb := '[]'::jsonb;
  response jsonb;
begin
  -- Account administration locks this row before changing roles. Authorize
  -- after that lock so a waiting command or retry observes a committed revocation.
  perform 1 from public.profiles where id = actor and active for share;
  if not found then raise insufficient_privilege; end if;
  perform private.require_json_calendar_scope(scope);
  if p_request_id is null or jsonb_typeof(p_payload) is distinct from 'object'
    or p_payload - array['format','version','scope','operations'] <> '{}'::jsonb
    or p_payload->>'format' is distinct from 'luminovia.calendar.commands'
    or p_payload->'version' is distinct from '1'::jsonb
    or jsonb_typeof(operations) is distinct from 'array'
    or octet_length(p_payload::text) > 1048576 then
    raise invalid_parameter_value using message = 'Invalid calendar command package';
  end if;
  if jsonb_array_length(operations) not between 1 and 100 then
    raise invalid_parameter_value using message = 'Calendar packages require 1 to 100 operations';
  end if;

  request_hash := sha256(convert_to(p_payload::text,'UTF8'));
  perform pg_advisory_xact_lock(hashtextextended('calendar-json:' || actor::text || ':' || p_request_id::text,0));
  select * into receipt from private.calendar_json_command_receipts
    where actor_id = actor and request_id = p_request_id;
  if found then
    if receipt.request_digest <> request_hash then
      raise invalid_parameter_value using message = 'Calendar request conflict';
    end if;
    return receipt.result;
  end if;

  allowed_fields := array['starts_at','ends_at','time_zone'] || case scope
    when 'personal' then array['title','description','meeting_url']
    when 'availability' then array['kind','notes','share_with_management']
    else array['title','description','link_url']
  end;
  -- Validate every operation before taking event locks. No JSON value can pick
  -- a different owner, request publication through content, or override versions.
  for entry in select value from jsonb_array_elements(operations) loop
    action := entry->>'action';
    changes := entry->'values';
    if jsonb_typeof(entry) is distinct from 'object'
      or entry - array['action','id','expected_version','values'] <> '{}'::jsonb
      or action is null
      or (scope = 'global' and action not in ('create','update','publish','unpublish','archive','recover'))
      or (scope <> 'global' and action not in ('create','update','delete')) then
      raise invalid_parameter_value using message = 'Invalid calendar operation';
    end if;
    if action = 'create' then
      if entry ?| array['id','expected_version'] then
        raise invalid_parameter_value using message = 'New calendar entries cannot include an ID or revision';
      end if;
    elsif jsonb_typeof(entry->'id') is distinct from 'string'
      or not pg_input_is_valid(entry->>'id','uuid')
      or jsonb_typeof(entry->'expected_version') is distinct from 'number'
      or entry->>'expected_version' !~ '^[1-9][0-9]{0,9}$'
      or not pg_input_is_valid(entry->>'expected_version','integer') then
      raise invalid_parameter_value using message = 'Changing an entry requires its ID and current revision';
    end if;
    if action in ('create','update') then
      if jsonb_typeof(changes) is distinct from 'object' or changes = '{}'::jsonb then
        raise invalid_parameter_value using message = 'Calendar content is required';
      end if;
      if exists (
        select 1 from jsonb_each(changes) field(name,value)
        where name <> all(allowed_fields) or
          jsonb_typeof(value) <> case when name = 'share_with_management' then 'boolean' else 'string' end
      ) or (action = 'create' and not changes ?& (
        array['starts_at','ends_at','time_zone'] || case when scope = 'availability' then 'kind' else 'title' end
      )) then
        raise invalid_parameter_value using message = 'Invalid calendar fields';
      end if;
      if exists (
        select 1 from jsonb_each_text(changes) field(name,value)
        where name in ('starts_at','ends_at') and
          (value !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}.*(Z|[+-][0-9]{2}:[0-9]{2})$'
            or not pg_input_is_valid(value,'timestamptz'))
      ) then
        raise invalid_parameter_value using message = 'Calendar times require explicit offsets';
      end if;
    elsif entry ? 'values' then
      raise invalid_parameter_value using message = 'Lifecycle operations do not accept content';
    end if;
  end loop;

  -- Direct personal updates lock the row before their native assignment-conflict
  -- trigger takes the actor advisory lock. Lock all affected rows first, in
  -- stable order, so a batch follows that same order even after its first write.
  if scope = 'personal' then
    perform 1 from public.personal_events event
    where event.user_id = actor and event.id in (
      select (item->>'id')::uuid from jsonb_array_elements(operations) source(item) where item ? 'id'
    )
    order by event.id for update;
  elsif scope = 'availability' then
    -- The availability RPCs take the actor lock before reading any row.
    perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(actor::text,0));
  elsif scope = 'global' then
    -- Managers may edit the same events. Use one order for multi-event batches.
    perform 1 from public.global_events event
    where event.id in (
      select (item->>'id')::uuid from jsonb_array_elements(operations) source(item) where item ? 'id'
    )
    order by event.id for update;
  end if;

  for entry in select value from jsonb_array_elements(operations) loop
    position := position + 1;
    action := entry->>'action';
    changes := coalesce(entry->'values','{}'::jsonb);
    event_id := (entry->>'id')::uuid;
    expected_version := (entry->>'expected_version')::integer;
    event_version := null;

    if scope = 'personal' then
      if action = 'create' then
        values_to_save := '{"description":"","meeting_url":""}'::jsonb || changes;
      else
        select * into personal from public.personal_events where id = event_id and user_id = actor for update;
        if not found then raise insufficient_privilege using message = 'Calendar entry unavailable'; end if;
        if personal.edit_version <> expected_version then
          raise serialization_failure using message = 'Calendar entry changed; reload';
        end if;
        values_to_save := private.calendar_json_editable_values(scope,to_jsonb(personal)) || changes;
      end if;
      if action = 'delete' then
        delete from public.personal_events where id = event_id and user_id = actor;
      else
        event_starts := (values_to_save->>'starts_at')::timestamptz;
        event_ends := (values_to_save->>'ends_at')::timestamptz;
        if length(btrim(values_to_save->>'title')) not between 1 and 200
          or length(values_to_save->>'description') > 10000
          or (values_to_save->>'meeting_url' <> '' and not private.personal_event_https_url(values_to_save->>'meeting_url'))
          or not isfinite(event_starts) or not isfinite(event_ends) or event_ends <= event_starts then
          raise invalid_parameter_value using message = 'Invalid personal appointment content';
        end if;
        if action = 'create' then
          insert into public.personal_events(user_id,title,description,meeting_url,starts_at,ends_at,time_zone)
          values(actor,btrim(values_to_save->>'title'),values_to_save->>'description',values_to_save->>'meeting_url',
            event_starts,event_ends,values_to_save->>'time_zone')
          returning id,edit_version into event_id,event_version;
        elsif values_to_save = private.calendar_json_editable_values(scope,to_jsonb(personal)) then
          event_version := personal.edit_version;
        else
          update public.personal_events
          set title = btrim(values_to_save->>'title'),description = values_to_save->>'description',
            meeting_url = values_to_save->>'meeting_url',starts_at = event_starts,ends_at = event_ends,
            time_zone = values_to_save->>'time_zone'
          where id = event_id and user_id = actor returning edit_version into event_version;
        end if;
      end if;
    elsif scope = 'availability' then
      if action = 'delete' then
        perform private.remove_lecturer_availability(event_id,expected_version);
      else
        if action = 'create' then
          event_id := gen_random_uuid();
          values_to_save := changes;
        else
          select * into availability from public.lecturer_availability where id = event_id and user_id = actor;
          if not found then raise insufficient_privilege using message = 'Calendar entry unavailable'; end if;
          if availability.version <> expected_version then
            raise serialization_failure using message = 'Calendar entry changed; reload';
          end if;
          values_to_save := private.calendar_json_editable_values(scope,to_jsonb(availability)) || changes;
          if values_to_save = private.calendar_json_editable_values(scope,to_jsonb(availability)) then
            event_version := availability.version;
          end if;
        end if;
        if event_version is null then
          perform private.save_lecturer_availability(event_id,values_to_save,coalesce(expected_version,0));
          select version into strict event_version from public.lecturer_availability where id = event_id and user_id = actor;
        end if;
      end if;
    else
      if action = 'create' then
        values_to_save := '{"description":"","link_url":""}'::jsonb || changes;
      elsif action = 'update' then
        select * into global_event from public.global_events where id = event_id for update;
        if not found then raise insufficient_privilege using message = 'Calendar entry unavailable'; end if;
        if global_event.version <> expected_version then
          raise serialization_failure using message = 'Calendar entry changed; reload';
        end if;
        values_to_save := private.calendar_json_editable_values(scope,to_jsonb(global_event)) || changes;
        -- Reimporting an unchanged published calendar must not withdraw every event.
        if global_event.archived_at is null and values_to_save = private.calendar_json_editable_values(scope,to_jsonb(global_event)) then
          event_version := global_event.version;
        end if;
      else
        values_to_save := '{}'::jsonb;
      end if;
      if event_version is null then
        managed_event := private.manage_global_event(event_id,
          case when action in ('create','update') then 'save' else action end,
          coalesce(expected_version,0),md5('calendar-json-global:' || p_request_id::text || ':' || position::text)::uuid,
          values_to_save);
        event_id := (managed_event->>'id')::uuid;
        event_version := (managed_event->>'version')::integer;
      end if;
    end if;

    results := results || jsonb_build_array(jsonb_build_object('action',action,'id',event_id,'version',event_version));
  end loop;

  response := jsonb_build_object('scope',scope,'results',results);
  insert into private.calendar_json_command_receipts(actor_id,request_id,request_digest,result)
  values(actor,p_request_id,request_hash,response);
  return response;
end;
$$;

create function public.json_calendar_snapshot(p_scope text,p_from timestamptz,p_to timestamptz) returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.json_calendar_snapshot(p_scope,p_from,p_to);
$$;

create function public.apply_json_calendar_commands(p_request_id uuid,p_payload jsonb) returns jsonb
language sql security invoker set search_path = '' as $$
  select private.apply_json_calendar_commands(p_request_id,p_payload);
$$;

revoke all on function private.bump_personal_event_edit_version(),private.require_json_calendar_scope(text),
  private.calendar_json_editable_values(text,jsonb),private.deletion_scope(text,uuid),
  private.deletion_scope_before_calendar_json(text,uuid),
  private.json_calendar_snapshot(text,timestamptz,timestamptz),public.json_calendar_snapshot(text,timestamptz,timestamptz),
  private.apply_json_calendar_commands(uuid,jsonb),public.apply_json_calendar_commands(uuid,jsonb)
from public,anon,authenticated,service_role;
grant execute on function private.json_calendar_snapshot(text,timestamptz,timestamptz),
  public.json_calendar_snapshot(text,timestamptz,timestamptz),
  private.apply_json_calendar_commands(uuid,jsonb),public.apply_json_calendar_commands(uuid,jsonb)
to authenticated;

notify pgrst, 'reload schema';
commit;
