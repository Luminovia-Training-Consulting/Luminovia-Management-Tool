-- Share ticket search, ownership and cursor pagination between the personal and
-- staff inboxes without changing the existing public support_tickets arguments.
begin;

create function private.support_inbox(
  p_scope text,
  p_search text,
  p_status text,
  p_before_at timestamptz,
  p_before_id uuid,
  p_limit integer
) returns jsonb
language plpgsql stable security definer set search_path='' as $$
declare
  manager boolean := private.has_permission('support.manage');
  items jsonb;
  last_row jsonb;
  more boolean;
begin
  if not private.actor_active() or (p_scope='staff' and not manager) then
    raise exception 'Support access denied' using errcode='42501';
  end if;
  if p_scope is null or p_scope not in ('own','staff','visible')
    or p_search is null or length(p_search)>200
    or p_status is null or p_status not in (
      '', 'open', 'in_progress', 'waiting_for_user', 'resolved', 'closed', 'active', 'finished'
    )
    or (p_scope='visible' and p_status in ('active','finished'))
    or p_limit is null or p_limit not between 1 and 100
    or (p_before_at is null)<>(p_before_id is null)
    or (p_before_at is not null and not isfinite(p_before_at)) then
    raise exception 'Invalid support filter' using errcode='22023';
  end if;

  select coalesce(jsonb_agg(to_jsonb(summary) order by summary.updated_at desc,summary.id desc),'[]'::jsonb)
  into items
  from (
    select t.id,t.title,t.category,t.status,t.priority,t.version,t.created_at,t.updated_at,
      requester.display_name requester_name, assignee.display_name assigned_name,
      t.requester_id=auth.uid() mine
    from private.support_tickets t
    join public.profiles requester on requester.id=t.requester_id
    left join public.profiles assignee on assignee.id=t.assigned_to
    where (t.requester_id=auth.uid() or (manager and p_scope<>'own'))
      and (
        p_status='' or t.status=p_status
        or (p_status='active' and t.status in ('open','in_progress'))
        or (p_status='finished' and t.status in ('resolved','closed'))
      )
      and (p_search='' or position(lower(trim(p_search)) in lower(t.title||' '||t.description))>0)
      and (p_before_at is null or (t.updated_at,t.id)<(p_before_at,p_before_id))
    order by t.updated_at desc,t.id desc
    limit p_limit+1
  ) summary;

  more := jsonb_array_length(items)>p_limit;
  if more then items := items-(jsonb_array_length(items)-1); end if;
  last_row := items->(jsonb_array_length(items)-1);
  return jsonb_build_object(
    'items',items,
    'has_more',more,
    'next_cursor',case when more then jsonb_build_object(
      'at',last_row->>'updated_at','id',last_row->>'id'
    ) else null end
  );
end;
$$;

create function public.support_inbox(
  p_scope text,
  p_search text default '',
  p_status text default '',
  p_before_at timestamptz default null,
  p_before_id uuid default null,
  p_limit integer default 40
) returns jsonb
language sql stable security invoker set search_path='' as $$
  select private.support_inbox(p_scope,p_search,p_status,p_before_at,p_before_id,p_limit);
$$;

-- The existing function still accepts precisely its earlier scope and filters.
create or replace function private.support_tickets(
  p_search text default '',
  p_status text default '',
  p_before_at timestamptz default null,
  p_before_id uuid default null,
  p_limit integer default 40
) returns jsonb
language sql stable security definer set search_path='' as $$
  select private.support_inbox('visible',p_search,p_status,p_before_at,p_before_id,p_limit);
$$;

revoke all on function private.support_inbox(text,text,text,timestamptz,uuid,integer),
  public.support_inbox(text,text,text,timestamptz,uuid,integer)
  from public,anon,authenticated,service_role;
grant execute on function private.support_inbox(text,text,text,timestamptz,uuid,integer),
  public.support_inbox(text,text,text,timestamptz,uuid,integer)
  to authenticated;

commit;
