begin;

-- Check the current room authority before visiting messages. Count the bounded
-- visible candidates before decrypting any ciphertext on the existing limit path.
create or replace function private.chat_search_messages(p_query text, p_kind text)
returns table(id uuid, title text, url text)
language plpgsql stable security definer set search_path = '' as $$
declare
  candidate record;
  plaintext text;
begin
  if p_kind not in ('', 'chats') then return; end if;
  for candidate in
    with visible_rooms as materialized (
      select member.room_id from public.chat_members member
      where member.user_id = auth.uid() and member.removed_at is null
        and private.can_access_chat_room(member.room_id)
    ), matched as materialized (
      select message.id, message.room_id, message.created_at
      from visible_rooms room join public.messages message on message.room_id = room.room_id
      where message.deleted_at is null and not exists (
        select 1 from private.chat_hidden_messages hidden
        where hidden.user_id = auth.uid() and hidden.message_id = message.id
      )
      order by message.created_at desc, message.id desc
      limit 10001
    )
    select checked.id, checked.room_id, message.body, checked.scope_count
    from (
      select matched.*, count(*) over () as scope_count from matched
    ) checked join public.messages message on message.id = checked.id
    order by checked.created_at desc, checked.id desc
  loop
    if candidate.scope_count > 10000 then
      raise exception 'Global chat search exceeds the safe scan limit; search within a conversation'
        using errcode = '54000';
    end if;
    plaintext := private.chat_decrypt_text(
      'message:' || candidate.id::text || ':' || candidate.room_id::text || ':body', candidate.body
    );
    if position(p_query in lower(plaintext)) > 0 then
      id := candidate.id;
      title := left(plaintext, 150);
      url := '/chats?room=' || candidate.room_id;
      return next;
    end if;
  end loop;
end;
$$;

commit;
