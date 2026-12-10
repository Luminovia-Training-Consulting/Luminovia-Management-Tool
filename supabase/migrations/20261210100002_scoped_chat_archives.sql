begin;

-- A saved archive belongs to its importer and remains attached to the original
-- room. Entries contain encrypted historical text but depend on native messages
-- for their lifetime and current visibility. Never write into live chat tables.
create table private.chat_archives (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references public.profiles(id) on delete cascade,
  room_id uuid not null references public.chat_rooms(id) on delete cascade,
  request_id uuid not null,
  fingerprint text not null,
  byte_count integer not null check (byte_count between 1 and 8388608),
  source text not null check (source in ('portal', 'legacy')),
  source_exported_at timestamptz not null,
  imported_at timestamptz not null default clock_timestamp(),
  unique (owner_id, request_id)
);
create index chat_archives_owner_room on private.chat_archives(owner_id, room_id);
create index chat_archives_room on private.chat_archives(room_id);
create table private.chat_archive_messages (
  archive_id uuid not null references private.chat_archives(id) on delete cascade,
  position integer not null check (position between 1 and 2000),
  message_id uuid not null references public.messages(id) on delete cascade,
  ciphertext text not null,
  primary key (archive_id, position),
  unique (archive_id, message_id)
);
create index chat_archive_messages_original on private.chat_archive_messages(message_id);
alter table private.chat_archives enable row level security;
alter table private.chat_archive_messages enable row level security;
revoke all on private.chat_archives, private.chat_archive_messages from public, anon, authenticated, service_role;

create function private.chat_archive_cutoff(p_room public.chat_rooms) returns timestamptz
language sql stable set search_path = '' as $$
  select case when coalesce(p_room.retention_hours, policy.hours) > 0
    then statement_timestamp() - make_interval(hours => coalesce(p_room.retention_hours, policy.hours))
    else '-infinity'::timestamptz end
  from private.chat_retention_default policy
$$;

create function private.chat_archive_message_visible(p_message public.messages, p_cutoff timestamptz)
returns boolean language sql stable set search_path = '' as $$
  select p_message.deleted_at is null and p_message.created_at > p_cutoff
    and not private.chat_message_hidden(p_message.id)
$$;

-- This projection deliberately omits IDs, storage paths, bytes and access
-- tokens. An archive cannot grant access to an attachment.
create function private.chat_archive_attachment(p_message public.messages) returns jsonb
language sql stable set search_path = '' as $$
  select jsonb_build_object('name', version.original_name,
    'size_bytes', version.size_bytes, 'mime_type', version.mime_type)
  from public.documents document
  join public.document_versions version on version.id = document.current_version_id
    and version.document_id = document.id and version.status = 'clean'
  where document.id = p_message.document_id and document.status = 'clean'
    and document.scope = 'room' and document.room_id = p_message.room_id
    and document.deleted_at is null and private.can_access_document(document.id)
    and not private.deletion_document_fenced(document.id)
$$;

create function private.chat_archive_fingerprint(p_room_id uuid, p_digest text, p_purpose text, p_version integer)
returns text language sql stable set search_path = '' as $$
  select private.chat_request_fingerprint(auth.uid(),
    'chat-archive:' || p_purpose || ':v1:' || installation.installation_id::text || ':' || p_room_id::text || ':' || p_digest,
    p_version)
  from private.installation_identity installation
$$;

create function private.export_chat_archive(p_room_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  room public.chat_rooms := private.chat_transfer_room(p_room_id);
  cutoff timestamptz := private.chat_archive_cutoff(room);
  ids uuid[];
  room_title text;
  result jsonb;
begin
  select array_agg(page.id order by page.created_at, page.id) into ids from (
    select message.id, message.created_at from public.messages message
    where message.room_id = p_room_id and message.created_at > cutoff
      and private.chat_archive_message_visible(message, cutoff)
    order by message.created_at desc, message.id desc limit 2001
  ) page;
  if cardinality(ids) > 2000 then
    raise exception 'Chat archive exceeds the message limit' using errcode = '54000';
  end if;
  if room.kind = 'dm' then
    select person.display_name into room_title from public.chat_members peer
    join public.profiles person on person.id = peer.user_id
    where peer.room_id = p_room_id and peer.user_id <> auth.uid() and peer.removed_at is null
      and private.can_chat_contact(peer.user_id)
    order by peer.joined_at, peer.user_id limit 1;
  else
    room_title := coalesce(nullif(room.title, ''), (select title from public.jobs where id = room.job_id));
  end if;
  select jsonb_build_object('format','luminovia.chat.archive','version',1,'exported_at',statement_timestamp(),
    'room', jsonb_build_object('id',p_room_id,'kind',room.kind,'title',coalesce(room_title,'')),
    'messages', coalesce(jsonb_agg(jsonb_build_object(
      'id', message.id, 'sender_name', person.display_name,
      'body', private.chat_decrypt_text('message:' || message.id::text || ':' || p_room_id::text || ':body', message.body),
      'created_at', message.created_at, 'edited_at', message.edited_at,
      'reply_to_id', case when reply.reply_to_id = any(ids) then reply.reply_to_id end,
      'reactions', coalesce((select jsonb_agg(jsonb_build_object('emoji',reaction.emoji,'count',reaction.total) order by reaction.emoji)
        from (select emoji, count(*) as total from public.message_reactions where message_id = message.id
          and removed_at is null group by emoji) reaction), '[]'::jsonb),
      'attachment', private.chat_archive_attachment(message)
    ) order by ordered.position), '[]'::jsonb)) into result
  from unnest(ids) with ordinality as ordered(id,position)
  join public.messages message on message.id = ordered.id
  join public.profiles person on person.id = message.sender_id
  left join private.chat_message_replies reply on reply.message_id = message.id;
  result := result || jsonb_build_object('proof', private.chat_archive_fingerprint(
    p_room_id, encode(extensions.digest(result::text, 'sha256'), 'hex'), 'file', null));
  if octet_length(result::text) > 8388608 then
    raise exception 'Chat archive exceeds the byte limit' using errcode = '54000';
  end if;
  return result;
end;
$$;

-- Old history pages did not contain IDs or a signature. Only recover rows
-- that uniquely match a message currently visible to this importer in this room.
create function private.match_legacy_chat_archive(p_room_id uuid, p_messages jsonb, p_cutoff timestamptz) returns jsonb
language plpgsql stable set search_path = '' as $$
declare
  message jsonb;
  matches uuid[];
  ids uuid[] := '{}'::uuid[];
  result jsonb := '[]'::jsonb;
begin
  if jsonb_array_length(p_messages) > 500 then raise invalid_parameter_value; end if;
  for message in select value from jsonb_array_elements(p_messages) loop
    if jsonb_typeof(message) is distinct from 'object'
      or (message - array['sender_name','body','created_at','edited_at']) <> '{}'::jsonb
      or jsonb_typeof(message->'sender_name') is distinct from 'string'
      or jsonb_typeof(message->'body') is distinct from 'string'
      or jsonb_typeof(message->'created_at') is distinct from 'string'
      or coalesce(jsonb_typeof(message->'edited_at'), '') not in ('string', 'null')
      or length(message->>'sender_name') > 120 or length(message->>'body') > 8000 then
      raise invalid_parameter_value;
    end if;
    select array_agg(candidate.id) into matches from (
      select live.id from public.messages live join public.profiles person on person.id = live.sender_id
      where live.room_id = p_room_id and live.created_at = (message->>'created_at')::timestamptz
        and live.edited_at is not distinct from (message->>'edited_at')::timestamptz
        and private.chat_archive_message_visible(live, p_cutoff)
        and person.display_name = message->>'sender_name'
        and private.chat_decrypt_text('message:' || live.id::text || ':' || p_room_id::text || ':body', live.body) = message->>'body'
      limit 2
    ) candidate;
    if coalesce(cardinality(matches),0) <> 1 or matches[1] = any(ids) then
      raise exception 'A history row has no unique visible match' using errcode = 'PT409';
    end if;
    ids := array_append(ids, matches[1]);
    result := result || jsonb_build_array(message || jsonb_build_object('id',matches[1],
      'attachment',null,'reply_to_id',null,'reactions','[]'::jsonb));
  end loop;
  return result;
end;
$$;

create function private.chat_archive_receipt(p_archive_id uuid, p_applied boolean, p_duplicate boolean,
  p_count integer, p_source text, p_exported_at timestamptz) returns jsonb
language sql stable set search_path = '' as $$
  select jsonb_build_object('archive_id',p_archive_id,'applied',p_applied,'duplicate',p_duplicate,
    'message_count',p_count,'source',p_source,'source_exported_at',p_exported_at)
$$;

create function private.import_chat_archive(p_room_id uuid, p_archive jsonb, p_request_id uuid, p_apply boolean)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  room public.chat_rooms := private.chat_transfer_room(p_room_id);
  owner uuid := auth.uid();
  cutoff timestamptz;
  byte_count integer;
  message_count integer;
  source_kind text;
  captured_at timestamptz;
  native_messages jsonb;
  file_proof text;
  proof_version integer;
  fingerprint text;
  package_digest text;
  saved private.chat_archives;
  saved_count integer;
  visible_count integer;
  stored_bytes bigint;
  stored_rooms integer;
begin
  if p_request_id is null or p_apply is null or jsonb_typeof(p_archive) is distinct from 'object'
    or p_archive->'version' is distinct from '1'::jsonb
    or jsonb_typeof(p_archive->'messages') is distinct from 'array'
    or jsonb_typeof(p_archive->'exported_at') is distinct from 'string'
    or jsonb_typeof(p_archive->'room') is distinct from 'object' then
    raise invalid_parameter_value;
  end if;
  byte_count := octet_length(p_archive::text);
  message_count := jsonb_array_length(p_archive->'messages');
  if byte_count > 8388608 or message_count > 2000 then
    raise exception 'Chat archive exceeds the transfer limit' using errcode = '54000';
  end if;
  captured_at := (p_archive->>'exported_at')::timestamptz;
  if message_count = 0 or not isfinite(captured_at) or captured_at > clock_timestamp() + interval '5 minutes' then
    raise invalid_parameter_value;
  end if;
  if p_archive#>>'{room,kind}' is distinct from room.kind then
    raise exception 'Chat archive does not match the current room type' using errcode = 'PT409';
  end if;
  if p_archive->>'format' = 'luminovia.chat.archive' then
    source_kind := 'portal';
    file_proof := p_archive->>'proof';
    if file_proof is null or file_proof !~ '^chat-hmac-v[1-9][0-9]{0,5}:[0-9a-f]{64}$'
      or p_archive#>>'{room,id}' is distinct from p_room_id::text then
      raise exception 'Chat archive proof does not match the current room' using errcode = 'PT409';
    end if;
    proof_version := substring(file_proof from '^chat-hmac-v([1-9][0-9]*):')::integer;
    if not exists (select 1 from private.chat_encryption_keys where version = proof_version) then
      raise exception 'Chat archive proof key is unavailable' using errcode = 'PT409';
    end if;
    if file_proof is distinct from private.chat_archive_fingerprint(
      p_room_id, encode(extensions.digest((p_archive-'proof')::text, 'sha256'), 'hex'), 'file', proof_version) then
      raise exception 'Chat archive proof does not match the current account' using errcode = 'PT409';
    end if;
    native_messages := p_archive->'messages';
  elsif p_archive->>'format' = 'luminovia.chat.history' then
    source_kind := 'legacy';
    if (p_archive - array['format','version','exported_at','room','has_older_messages','next_before_at','next_before_id','messages']) <> '{}'::jsonb then
      raise invalid_parameter_value;
    end if;
  else
    raise invalid_parameter_value;
  end if;

  if p_apply then
    -- Keep native course and member lock order, then serialize a single
    -- account's archive quota and request receipts. Lock source rows before save.
    if room.kind = 'participant_course' then perform private.lock_course_chat_poster(p_room_id); end if;
    perform 1 from public.chat_rooms where id = p_room_id for share;
    perform 1 from public.chat_members where room_id = p_room_id and user_id = owner and removed_at is null for share;
    perform 1 from public.profiles where id = owner and active for share;
    perform pg_advisory_xact_lock(hashtextextended('chat-archive:' || owner::text,0));
    room := private.chat_transfer_room(p_room_id);
  end if;
  cutoff := private.chat_archive_cutoff(room);
  native_messages := coalesce(native_messages, private.match_legacy_chat_archive(p_room_id, p_archive->'messages', cutoff));
  package_digest := encode(extensions.digest(p_archive::text, 'sha256'),'hex');

  -- A retained receipt is scoped to the current room, inputs and account.
  select archive.* into saved from private.chat_archives archive
  where archive.owner_id = owner and archive.request_id = p_request_id;
  if found and (saved.room_id <> p_room_id or saved.fingerprint is distinct from private.chat_archive_fingerprint(
    p_room_id,package_digest,'save',substring(saved.fingerprint from '^chat-hmac-v([1-9][0-9]*):')::integer)) then
    raise exception 'Chat archive request conflicts with a previous import' using errcode = 'PT409';
  end if;
  if saved.id is null then
    select archive.* into saved from private.chat_archives archive
    where archive.owner_id = owner and archive.room_id = p_room_id
      and archive.fingerprint = private.chat_archive_fingerprint(p_room_id,package_digest,'save',
        substring(archive.fingerprint from '^chat-hmac-v([1-9][0-9]*):')::integer)
    order by archive.id limit 1;
  end if;
  if saved.id is not null then
    select count(*) into visible_count from private.chat_archive_messages entry
    join public.messages live on live.id = entry.message_id and live.room_id = p_room_id
    where entry.archive_id = saved.id and private.chat_archive_message_visible(live, cutoff);
    return private.chat_archive_receipt(saved.id, p_apply, true, visible_count, saved.source, saved.source_exported_at);
  end if;

  if p_apply then
    perform 1 from public.messages live
    join jsonb_array_elements(native_messages) item(value) on live.id = (item.value->>'id')::uuid
    where live.room_id = p_room_id order by live.id for share of live;
  end if;
  select count(*) into visible_count from public.messages live
  join jsonb_array_elements(native_messages) item(value) on live.id = (item.value->>'id')::uuid
  where live.room_id = p_room_id and private.chat_archive_message_visible(live, cutoff)
    and (not p_apply or not private.deletion_row_fenced('public.messages',to_jsonb(live)));
  if visible_count <> message_count then
    raise exception 'Some source messages are no longer available' using errcode = 'PT409';
  end if;
  if not p_apply then
    return private.chat_archive_receipt(null, false, false, message_count, source_kind, captured_at);
  end if;

  select count(*), coalesce(sum(archive.byte_count),0), count(*) filter (where archive.room_id = p_room_id)
    into saved_count, stored_bytes, stored_rooms from private.chat_archives archive where archive.owner_id = owner;
  if saved_count >= 20 or stored_rooms >= 5 or stored_bytes + byte_count > 33554432 then
    raise exception 'Private chat archive quota reached' using errcode = 'PT429';
  end if;
  fingerprint := private.chat_archive_fingerprint(p_room_id,package_digest,'save',null);
  insert into private.chat_archives(owner_id,room_id,request_id,fingerprint,byte_count,source,source_exported_at)
    values(owner,p_room_id,p_request_id,fingerprint,byte_count,source_kind,captured_at)
    returning * into saved;
  insert into private.chat_archive_messages(archive_id,position,message_id,ciphertext)
  select saved.id, item.position::integer, (item.value->>'id')::uuid,
    private.chat_encrypt_text('archive:' || saved.id::text || ':' || item.position::text,
      (item.value - 'attachment' || jsonb_build_object('attachment_hash', case
        when jsonb_typeof(item.value->'attachment') = 'object'
        then encode(extensions.digest((item.value->'attachment')::text,'sha256'),'hex') end))::text)
  from jsonb_array_elements(native_messages) with ordinality item(value,position);
  insert into public.audit_events(actor_id,action,resource_id,details)
    values(owner,'chat.archive.imported',saved.id,'{}'::jsonb);
  return private.chat_archive_receipt(saved.id, true, false, message_count, source_kind, captured_at);
end;
$$;

create function private.chat_archive_summary(p_archive private.chat_archives, p_cutoff timestamptz) returns jsonb
language sql stable set search_path = '' as $$
  select jsonb_build_object('id',p_archive.id,'source',p_archive.source,
    'source_exported_at',p_archive.source_exported_at,'imported_at',p_archive.imported_at,
    'message_count',(select count(*) from private.chat_archive_messages entry
      join public.messages live on live.id = entry.message_id and live.room_id = p_archive.room_id
      where entry.archive_id = p_archive.id and private.chat_archive_message_visible(live,p_cutoff)))
$$;

create function private.list_chat_archives(p_room_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  cutoff timestamptz := private.chat_archive_cutoff(private.chat_transfer_room(p_room_id));
  result jsonb;
begin
  select coalesce(jsonb_agg(private.chat_archive_summary(archive,cutoff) order by archive.imported_at desc,archive.id), '[]'::jsonb)
    into result from private.chat_archives archive where archive.room_id = p_room_id and archive.owner_id = auth.uid();
  return jsonb_build_object('items',result);
end;
$$;

create function private.read_chat_archive(p_room_id uuid, p_archive_id uuid, p_before_position integer) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  cutoff timestamptz := private.chat_archive_cutoff(private.chat_transfer_room(p_room_id));
  saved private.chat_archives;
  page jsonb;
  boundary integer;
begin
  if p_before_position is not null and p_before_position not between 1 and 2000 then raise invalid_parameter_value; end if;
  select * into saved from private.chat_archives where id = p_archive_id and room_id = p_room_id and owner_id = auth.uid();
  if not found then raise insufficient_privilege; end if;
  with visible as materialized (
    select entry.position, entry.ciphertext, live as source
    from private.chat_archive_messages entry join public.messages live on live.id = entry.message_id and live.room_id = p_room_id
    where entry.archive_id = saved.id and entry.position < coalesce(p_before_position,2001)
      and private.chat_archive_message_visible(live,cutoff)
    order by entry.position desc limit 101
  ), decoded as materialized (
    select visible.position, private.chat_decrypt_text('archive:' || saved.id::text || ':' || visible.position::text,
      visible.ciphertext)::jsonb as content, private.chat_archive_attachment(visible.source) as attachment
    from visible order by visible.position desc limit 100
  )
  select coalesce(jsonb_agg(decoded.content - 'attachment_hash' || jsonb_build_object(
    'position',decoded.position,
    'attachment',case when encode(extensions.digest(decoded.attachment::text,'sha256'),'hex') = decoded.content->>'attachment_hash'
      then decoded.attachment end,
    'reply_to_id', (select parent.id from public.messages parent where parent.id = (decoded.content->>'reply_to_id')::uuid
      and parent.room_id = p_room_id and private.chat_archive_message_visible(parent,cutoff)
      and exists (select 1 from private.chat_archive_messages entry
        where entry.archive_id = saved.id and entry.message_id = parent.id))
  ) order by decoded.position), '[]'::jsonb),
    case when (select count(*) from visible) > 100 then min(decoded.position) end
  into page,boundary from decoded;
  return jsonb_build_object('archive',private.chat_archive_summary(saved,cutoff),'messages',page,'next_before_position',boundary);
end;
$$;

create function private.delete_chat_archive(p_room_id uuid, p_archive_id uuid) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  owner uuid := auth.uid();
  deleted boolean;
begin
  perform private.chat_transfer_room(p_room_id);
  perform pg_advisory_xact_lock(hashtextextended('chat-archive:' || owner::text,0));
  delete from private.chat_archives where id = p_archive_id and room_id = p_room_id and owner_id = owner;
  deleted := found;
  if deleted then
    insert into public.audit_events(actor_id,action,resource_id,details)
      values(owner,'chat.archive.removed',p_archive_id,'{}'::jsonb);
  end if;
  return jsonb_build_object('deleted',deleted);
end;
$$;

-- A later deletion or personal hide purges the archived text as well as
-- retracting the live row. Physical message expiry uses the foreign key.
create function private.retract_hidden_chat_archive_message() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  delete from private.chat_archive_messages entry using private.chat_archives archive
  where entry.archive_id = archive.id and entry.message_id = new.message_id and archive.owner_id = new.user_id;
  return new;
end;
$$;
create function private.retract_deleted_chat_archive_message() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  delete from private.chat_archive_messages where message_id = new.id;
  return new;
end;
$$;
create trigger chat_archive_hidden after insert on private.chat_hidden_messages
  for each row execute function private.retract_hidden_chat_archive_message();
create trigger chat_archive_soft_deleted after update of deleted_at on public.messages
  for each row when (new.deleted_at is not null and old.deleted_at is null)
  execute function private.retract_deleted_chat_archive_message();

-- Include all archive rows in the reviewed physical deletion graph. A message
-- deletes its archive entries, never the other messages in the same archive.
alter function private.deletion_scope(text,uuid) rename to deletion_scope_before_chat_archives;
create function private.deletion_scope(p_kind text, p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  scope jsonb := private.deletion_scope_before_chat_archives(p_kind,p_id);
  profiles text := private.deletion_selector(scope,'public.profiles');
  rooms text := private.deletion_selector(scope,'public.chat_rooms');
  messages text := private.deletion_selector(scope,'public.messages');
  archives text;
  entries text;
begin
  if profiles is not null then
    archives := format('x.owner_id in (select p.id from public.profiles p where %s)',replace(profiles,'x.','p.'));
  end if;
  if rooms is not null then
    archives := concat_ws(' or ', archives, format('x.room_id in (select r.id from public.chat_rooms r where %s)',replace(rooms,'x.','r.')));
  end if;
  if archives is not null then
    scope := private.deletion_add_scope(scope,'private.chat_archives',archives);
    entries := format('x.archive_id in (select a.id from private.chat_archives a where %s)',replace(archives,'x.','a.'));
  end if;
  if messages is not null then
    entries := concat_ws(' or ', entries, format('x.message_id in (select m.id from public.messages m where %s)',replace(messages,'x.','m.')));
  end if;
  if entries is not null then scope := private.deletion_add_scope(scope,'private.chat_archive_messages',entries); end if;
  return scope;
end;
$$;
revoke all on function private.deletion_scope_before_chat_archives(text,uuid), private.deletion_scope(text,uuid)
  from public, anon, authenticated, service_role;

create function public.export_chat_archive(p_room_id uuid) returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.export_chat_archive(p_room_id)
$$;
create function public.import_chat_archive(p_room_id uuid, p_archive jsonb, p_request_id uuid, p_apply boolean default false)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.import_chat_archive(p_room_id,p_archive,p_request_id,p_apply)
$$;
create function public.list_chat_archives(p_room_id uuid) returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.list_chat_archives(p_room_id)
$$;
create function public.read_chat_archive(p_room_id uuid, p_archive_id uuid, p_before_position integer default null)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.read_chat_archive(p_room_id,p_archive_id,p_before_position)
$$;
create function public.delete_chat_archive(p_room_id uuid, p_archive_id uuid) returns jsonb
language sql security invoker set search_path = '' as $$
  select private.delete_chat_archive(p_room_id,p_archive_id)
$$;
revoke all on function private.chat_archive_cutoff(public.chat_rooms), private.chat_archive_message_visible(public.messages,timestamptz),
  private.chat_archive_attachment(public.messages), private.chat_archive_fingerprint(uuid,text,text,integer),
  private.match_legacy_chat_archive(uuid,jsonb,timestamptz), private.chat_archive_receipt(uuid,boolean,boolean,integer,text,timestamptz),
  private.chat_archive_summary(private.chat_archives,timestamptz),
  private.retract_hidden_chat_archive_message(), private.retract_deleted_chat_archive_message(),
  private.export_chat_archive(uuid), public.export_chat_archive(uuid),
  private.import_chat_archive(uuid,jsonb,uuid,boolean), public.import_chat_archive(uuid,jsonb,uuid,boolean),
  private.list_chat_archives(uuid), public.list_chat_archives(uuid),
  private.read_chat_archive(uuid,uuid,integer), public.read_chat_archive(uuid,uuid,integer),
  private.delete_chat_archive(uuid,uuid), public.delete_chat_archive(uuid,uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.export_chat_archive(uuid), public.export_chat_archive(uuid),
  private.import_chat_archive(uuid,jsonb,uuid,boolean), public.import_chat_archive(uuid,jsonb,uuid,boolean),
  private.list_chat_archives(uuid), public.list_chat_archives(uuid),
  private.read_chat_archive(uuid,uuid,integer), public.read_chat_archive(uuid,uuid,integer),
  private.delete_chat_archive(uuid,uuid), public.delete_chat_archive(uuid,uuid)
  to authenticated;

-- Internal learners reach the same membership-protected API through the
-- participant REST fence. Dedicated Academy editions keep their own gate.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.require_portal_access()'::regprocedure);
  anchor constant text := $old$current_setting('request.path', true) = '/rpc/course_workspace_navigation'$old$;
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the scoped participant REST read gate';
  end if;
  execute replace(definition,anchor,
    $new$(current_setting('request.path', true) = '/rpc/course_workspace_navigation'
      or ((select edition from private.installation_identity) = 'internal' and (
        current_setting('request.path', true) in (
          '/rpc/export_chat_history','/rpc/export_chat_archive','/rpc/list_chat_archives','/rpc/read_chat_archive')
        or (current_setting('request.method', true) = 'POST' and current_setting('request.path', true) in (
          '/rpc/import_chat_archive','/rpc/delete_chat_archive')))))$new$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
