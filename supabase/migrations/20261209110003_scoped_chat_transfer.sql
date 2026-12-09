begin;

-- Keep chat transfers inside the internal portal and the ordinary current
-- membership boundary. Company read-only course access and audited inspection
-- deliberately do not confer permission to download or bulk send a transcript.
create function private.chat_transfer_room(p_room_id uuid) returns public.chat_rooms
language plpgsql stable security invoker set search_path = '' as $$
declare
  room public.chat_rooms;
begin
  if (select edition from private.installation_identity) is distinct from 'internal'
    or private.can_access_chat_room(p_room_id) is not true then
    raise insufficient_privilege;
  end if;
  select * into strict room from public.chat_rooms where id = p_room_id;
  if room.kind = 'participant_course' and exists (
    select 1 from public.course_runs run
    join private.course_chat_protection_settings setting
      on setting.organisation_id is null or setting.organisation_id = run.organisation_id
    where run.id = room.course_run_id and setting.enabled
  ) then
    raise exception 'Transfers are disabled for this protected course chat' using errcode = 'PT403';
  end if;
  return room;
end;
$$;

-- Select the authorised timestamp window before decrypting. Retention applies
-- immediately to downloads even if the scheduled pruning job has yet to run.
create function private.export_chat_history(
  p_room_id uuid, p_before_at timestamptz, p_before_id uuid
) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  room public.chat_rooms := private.chat_transfer_room(p_room_id);
  export_at timestamptz := statement_timestamp();
  hours integer;
  room_title text;
  actor uuid := auth.uid();
  result jsonb;
begin
  if (p_before_at is null) <> (p_before_id is null)
    or (p_before_at is not null and not isfinite(p_before_at)) then
    raise invalid_parameter_value;
  end if;
  select coalesce(room.retention_hours, policy.hours) into strict hours
    from private.chat_retention_default policy;
  if room.kind = 'dm' then
    select person.display_name into room_title from public.chat_members peer
      join public.profiles person on person.id = peer.user_id
      where peer.room_id = p_room_id and peer.user_id <> actor and peer.removed_at is null
        and private.can_chat_contact(peer.user_id)
      order by peer.joined_at, peer.user_id limit 1;
  else
    room_title := coalesce(nullif(room.title, ''), (select title from public.jobs where id = room.job_id));
  end if;
  with visible as materialized (
    select message.id, message.body, message.sender_id, message.created_at, message.edited_at
    from public.messages message
    where message.room_id = p_room_id and message.deleted_at is null
      and message.created_at <= coalesce(p_before_at, 'infinity'::timestamptz)
      and (p_before_at is null or (message.created_at, message.id) < (p_before_at, p_before_id))
      and message.created_at > case when hours > 0 then export_at - make_interval(hours => hours)
        else '-infinity'::timestamptz end
      and not exists (
        select 1 from private.chat_hidden_messages hidden
        where hidden.user_id = actor and hidden.message_id = message.id
      )
    order by message.created_at desc, message.id desc
    limit 501
  ), page as materialized (
    select * from visible order by created_at desc, id desc limit 500
  ), boundary as (
    select created_at, id from page where (select count(*) > 500 from visible)
    order by created_at, id limit 1
  )
  select jsonb_build_object(
    'format', 'luminovia.chat.history', 'version', 1, 'exported_at', export_at,
    'room', jsonb_build_object('kind', room.kind, 'title', coalesce(room_title, '')),
    'has_older_messages', exists(select 1 from boundary),
    'next_before_at', (select created_at from boundary),
    'next_before_id', (select id from boundary),
    'messages', coalesce(jsonb_agg(jsonb_build_object(
      'sender_name', person.display_name,
      'body', private.chat_decrypt_text('message:' || message.id::text || ':' || p_room_id::text || ':body', message.body),
      'created_at', message.created_at, 'edited_at', message.edited_at
    ) order by message.created_at, message.id), '[]'::jsonb)
  ) into result
  from page message join public.profiles person on person.id = message.sender_id;
  return result;
end;
$$;

-- Retry receipts retain only a content fingerprint and structural metadata.
-- The first message owns the receipt lifecycle, including retention pruning.
create table private.chat_message_draft_imports (
  actor_id uuid not null,
  request_id uuid not null,
  first_message_id uuid not null references public.messages(id) on delete cascade,
  request_fingerprint text not null,
  primary key (actor_id, request_id)
);
alter table private.chat_message_draft_imports enable row level security;
revoke all on private.chat_message_draft_imports from public, anon, authenticated, service_role;
create index chat_message_draft_import_first_message on private.chat_message_draft_imports(first_message_id);

-- Receipt ownership follows the exact messages already in a reviewed deletion
-- scope. This preserves the ordinary room/message cascade and its fingerprint.
alter function private.deletion_scope(text,uuid) rename to deletion_scope_before_chat_draft_imports;
create function private.deletion_scope(p_kind text, p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  scope jsonb := private.deletion_scope_before_chat_draft_imports(p_kind,p_id);
  messages text := private.deletion_selector(scope,'public.messages');
begin
  if messages is null then return scope; end if;
  return private.deletion_add_scope(scope,'private.chat_message_draft_imports',
    format('x.first_message_id in (select message.id from public.messages message where %s)',
      replace(messages,'x.','message.')));
end;
$$;
revoke all on function private.deletion_scope_before_chat_draft_imports(text,uuid), private.deletion_scope(text,uuid)
  from public, anon, authenticated, service_role;

-- Drafts are submitted as new plain-text messages by the authenticated sender.
-- Normal chat send owns rate limits, encryption, room-specific fences and
-- notices. A failed send rolls back the entire batch and its retry receipt.
create function private.import_chat_message_drafts(
  p_room_id uuid, p_document jsonb, p_request_id uuid, p_apply boolean
) returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  room public.chat_rooms;
  actor uuid := auth.uid();
  message_count integer;
  digest text;
  prior_fingerprint text;
  key_version integer;
  first_message uuid;
  sent_message uuid;
  draft record;
begin
  if not private.has_role(array['owner','admin','management','client']) then
    raise insufficient_privilege;
  end if;
  room := private.chat_transfer_room(p_room_id);
  if p_request_id is null or p_apply is null or jsonb_typeof(p_document) is distinct from 'object'
    or octet_length(p_document::text) > 165000
    or p_document->'format' is distinct from '"luminovia.chat.message-drafts"'::jsonb
    or p_document->'version' is distinct from '1'::jsonb
    or jsonb_typeof(p_document->'messages') is distinct from 'array'
    or p_document - 'format' - 'version' - 'messages' <> '{}'::jsonb then
    raise invalid_parameter_value;
  end if;
  message_count := jsonb_array_length(p_document->'messages');
  if message_count not between 1 and 5 then raise invalid_parameter_value; end if;
  for draft in select value as item from jsonb_array_elements(p_document->'messages') loop
    if jsonb_typeof(draft.item) is distinct from 'object'
      or jsonb_typeof(draft.item->'body') is distinct from 'string'
      or draft.item - 'body' <> '{}'::jsonb
      or length(draft.item->>'body') > 8000 or draft.item->>'body' !~ '[^[:space:]]' then
      raise invalid_parameter_value;
    end if;
  end loop;
  if p_apply then
    -- Preserve the native course lock order, then fence current actor roles for
    -- this command. Ordinary sends continue to share the native sender lock.
    if room.kind = 'participant_course' then perform private.lock_course_chat_poster(p_room_id); end if;
    perform 1 from public.profiles where id = actor and active for share;
    perform 1 from public.user_roles where user_id = actor order by role for share;
    if not private.has_role(array['owner','admin','management','client']) then
      raise insufficient_privilege;
    end if;
    perform private.chat_transfer_room(p_room_id);
    perform pg_advisory_xact_lock(hashtextextended('chat-send:' || actor::text, 0));
    digest := 'chat-draft-import:' || p_room_id::text || ':'
      || encode(extensions.digest(p_document::text, 'sha256'), 'hex');
    select request_fingerprint into prior_fingerprint from private.chat_message_draft_imports
      where actor_id = actor and request_id = p_request_id;
    if found then
      key_version := substring(prior_fingerprint from '^chat-hmac-v([1-9][0-9]*):')::integer;
      if prior_fingerprint is distinct from private.chat_request_fingerprint(actor, digest, key_version) then
        raise exception 'Chat draft request conflicts with a previous import' using errcode = 'PT409';
      end if;
    else
      -- If the receipt owner was removed but some later messages survive, do
      -- not reconstruct the incomplete batch. Complete expiry follows the
      -- native send receipt lifecycle.
      if exists (
        select 1 from generate_series(1, 5) line(position)
        join public.messages previous on previous.sender_id = actor and previous.client_id =
          md5('chat-draft-import:' || p_request_id::text || ':' || line.position::text)::uuid
      ) then
        raise exception 'Part of this chat draft request is no longer available' using errcode = 'PT409';
      end if;
      for draft in select value->>'body' as body, position
        from jsonb_array_elements(p_document->'messages') with ordinality as item(value,position)
        order by position
      loop
        sent_message := private.send_message(p_room_id, draft.body,
          md5('chat-draft-import:' || p_request_id::text || ':' || draft.position::text)::uuid, null);
        first_message := coalesce(first_message, sent_message);
      end loop;
      insert into private.chat_message_draft_imports(actor_id,request_id,first_message_id,request_fingerprint)
      values(actor,p_request_id,first_message,private.chat_request_fingerprint(actor,digest,null));
    end if;
  end if;
  return jsonb_build_object('format', 'luminovia.chat.message-drafts.receipt', 'version', 1,
    'applied', p_apply, 'count', message_count);
end;
$$;

create function public.export_chat_history(
  p_room_id uuid, p_before_at timestamptz default null, p_before_id uuid default null
) returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.export_chat_history(p_room_id, p_before_at, p_before_id);
$$;
create function public.import_chat_message_drafts(
  p_room_id uuid, p_document jsonb, p_request_id uuid, p_apply boolean default false
) returns jsonb language sql security invoker set search_path = '' as $$
  select private.import_chat_message_drafts(p_room_id,p_document,p_request_id,p_apply);
$$;
revoke all on function private.chat_transfer_room(uuid), private.export_chat_history(uuid,timestamptz,uuid),
  public.export_chat_history(uuid,timestamptz,uuid),
  private.import_chat_message_drafts(uuid,jsonb,uuid,boolean), public.import_chat_message_drafts(uuid,jsonb,uuid,boolean)
  from public, anon, authenticated, service_role;
grant execute on function private.export_chat_history(uuid,timestamptz,uuid),
  public.export_chat_history(uuid,timestamptz,uuid),
  private.import_chat_message_drafts(uuid,jsonb,uuid,boolean), public.import_chat_message_drafts(uuid,jsonb,uuid,boolean)
  to authenticated;

notify pgrst, 'reload schema';
commit;
