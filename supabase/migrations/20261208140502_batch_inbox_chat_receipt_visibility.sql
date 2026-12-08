begin;

-- The inbox counts and pages only the actor's receipts. Chat notices can share
-- one current room check without re-running the target resolver for each old
-- receipt. Non-chat visibility and the final link projection are unchanged.
create or replace function private.notification_inbox(
  p_unread_only boolean default false, p_before_at timestamptz default null,
  p_before_id uuid default null, p_limit integer default 40
) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  result jsonb;
  total bigint;
  dedicated boolean := (select edition from private.installation_identity) <> 'internal';
begin
  if not private.learning_actor() then
    raise exception 'Account inactive' using errcode = '42501';
  end if;
  if p_unread_only is null or p_limit is null or p_limit not between 1 and 100 or
     ((p_before_at is null) <> (p_before_id is null)) or
     (p_before_at is not null and not isfinite(p_before_at)) then
    raise exception 'Invalid inbox cursor' using errcode = '22023';
  end if;

  with visible_chat as materialized (
    select room.id
    from public.chat_members membership join public.chat_rooms room on room.id = membership.room_id
    where membership.user_id = auth.uid() and membership.removed_at is null
      and case when dedicated then
        private.academy_course_chat_member(room.id) and exists (
          select from public.course_runs run join public.course_templates template on template.id = run.template_id
          where run.id = room.course_run_id and run.archived_at is null
        )
      else private.can_access_chat_room(room.id)
        and (not (select private.participant_actor()) or (room.kind = 'participant_course' and room.course_run_id is not null))
      end
  ), unread_chats as (
    select count(*) as count
    from public.notifications item
    join public.messages message on message.id = item.resource_id and message.deleted_at is null
    join visible_chat room on room.id = message.room_id
    where item.user_id = auth.uid() and item.read_at is null and item.kind = 'chat_message'
  ), unread_other as (
    select count(*) as count
    from public.notifications item
    where item.user_id = auth.uid() and item.read_at is null and item.kind is distinct from 'chat_message'
      and private.notification_currently_visible(item.kind, item.resource_id)
  ), latest_chat as (
    select item.id, item.kind, item.resource_id, item.read_at, item.created_at
    from public.notifications item
    join public.messages message on message.id = item.resource_id and message.deleted_at is null
    join visible_chat room on room.id = message.room_id
    where item.user_id = auth.uid() and item.kind = 'chat_message'
      and (not p_unread_only or item.read_at is null)
      and (p_before_at is null or (item.created_at, item.id) < (p_before_at, p_before_id))
    order by item.created_at desc, item.id desc limit p_limit
  ), latest_other as (
    select item.id, item.kind, item.resource_id, item.read_at, item.created_at
    from public.notifications item
    where item.user_id = auth.uid() and item.kind is distinct from 'chat_message'
      and (not p_unread_only or item.read_at is null)
      and (p_before_at is null or (item.created_at, item.id) < (p_before_at, p_before_id))
      and private.notification_currently_visible(item.kind, item.resource_id)
    order by item.created_at desc, item.id desc limit p_limit
  ), latest as (
    select * from latest_chat union all select * from latest_other
    order by created_at desc, id desc limit p_limit
  )
  select unread_chats.count + unread_other.count,
    coalesce((select jsonb_agg(
      jsonb_build_object('id', item.id, 'kind', item.kind, 'read_at', item.read_at, 'created_at', item.created_at)
      || private.notification_target(item.kind, item.resource_id)
      order by item.created_at desc, item.id desc
    ) from latest item), '[]'::jsonb) into total, result
  from unread_chats, unread_other;
  return jsonb_build_object('items', result, 'unread_count', total, 'as_of', now());
end;
$$;

commit;
