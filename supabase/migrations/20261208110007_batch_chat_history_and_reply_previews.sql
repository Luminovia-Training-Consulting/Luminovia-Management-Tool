begin;

-- Combine the existing authorised projections in one statement snapshot. The
-- history function applies the room, search and cursor checks before taking the
-- page. The reply projection receives only the selected IDs and their versions.
create function public.chat_history_page(
  p_room_id uuid, p_before_at timestamptz default null, p_before_id uuid default null,
  p_search text default ''
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  with visible_messages as materialized (
    select * from public.chat_messages_with_mentions(p_room_id, p_before_at, p_before_id, p_search, 40)
  ), reply_lookup as materialized (
    select public.chat_reply_previews(p_room_id,
      array_agg(message.id order by message.created_at desc, message.id desc),
      array_agg(message.content_version order by message.created_at desc, message.id desc)
    ) as by_child
    from visible_messages message
    having count(*) > 0
  )
  select coalesce(jsonb_agg(
    -- An absent reply and a reply whose parent is unavailable have different
    -- transcript displays. Only decorate messages present in the lookup.
    case when reply.by_child ? message.id::text then
      to_jsonb(message) || jsonb_build_object('reply', reply.by_child -> message.id::text)
    else to_jsonb(message) end
    order by message.created_at desc, message.id desc
  ), '[]'::jsonb)
  from visible_messages message cross join reply_lookup reply;
$$;
revoke all on function public.chat_history_page(uuid,timestamptz,uuid,text) from public, anon, authenticated, service_role;
grant execute on function public.chat_history_page(uuid,timestamptz,uuid,text) to authenticated;

notify pgrst, 'reload schema';
commit;
