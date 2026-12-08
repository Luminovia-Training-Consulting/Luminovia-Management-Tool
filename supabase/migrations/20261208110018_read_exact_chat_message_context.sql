begin;

-- Read an exact historical message and up to seven previous messages after
-- current room and personal visibility checks. The room cursor index locates
-- the exclusive boundary without paging newer history.
create function private.chat_history_context(p_room_id uuid, p_message_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  target_at timestamptz;
  newer_at timestamptz;
  newer_id uuid;
  page jsonb;
begin
  if not private.can_access_chat_room(p_room_id) then
    raise exception 'Room access denied' using errcode = '42501';
  end if;
  select message.created_at into target_at
    from public.messages message
    where message.room_id = p_room_id and message.id = p_message_id
      and message.deleted_at is null
      and not exists (
        select 1 from private.chat_hidden_messages hidden
        where hidden.user_id = auth.uid() and hidden.message_id = message.id
      );
  if not found then return null; end if;

  -- The next physical tuple is used only as an exclusive cursor. Neither its
  -- identity nor content is returned, even if it is hidden for this member.
  select message.created_at, message.id into newer_at, newer_id
    from public.messages message
    where message.room_id = p_room_id
      and message.created_at >= target_at
      and (message.created_at, message.id) > (target_at, p_message_id)
    order by message.created_at, message.id
    limit 1;

  page := public.chat_history_page(p_room_id, newer_at, newer_id, '');
  if (page -> 0 ->> 'id') is distinct from p_message_id::text then
    return null;
  end if;
  return (
    select jsonb_agg(entry.item order by entry.position)
    from jsonb_array_elements(page) with ordinality as entry(item, position)
    where entry.position <= 8
  );
end;
$$;

create function public.chat_history_context(p_room_id uuid, p_message_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.chat_history_context(p_room_id, p_message_id);
$$;
revoke all on function private.chat_history_context(uuid,uuid), public.chat_history_context(uuid,uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.chat_history_context(uuid,uuid), public.chat_history_context(uuid,uuid)
  to authenticated;

notify pgrst, 'reload schema';
commit;
