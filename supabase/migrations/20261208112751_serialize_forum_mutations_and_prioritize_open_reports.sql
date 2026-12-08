begin;

-- Serialize changes to a discussion before its posts. Reply creation already
-- takes the author's rate-limit lock before the thread, and answer selection
-- takes the thread before the deferred foreign key checks the accepted post.
create or replace function private.edit_forum_post(
  p_post_id uuid, p_content jsonb, p_expected_version int
) returns void language plpgsql security definer set search_path = '' as $$
declare
  target_thread uuid;
  post public.forum_posts;
  thread public.forum_threads;
  plain text;
begin
  select fp.thread_id into target_thread
  from public.forum_posts fp
  where fp.id = p_post_id and fp.author_id = auth.uid() and fp.deleted_at is null;
  if not found or not private.can_read_forum(target_thread) then
    raise exception 'Forum edit denied' using errcode = '42501';
  end if;
  plain := private.knowledge_text(p_content);
  if length(trim(coalesce(plain, ''))) = 0 then
    raise exception 'Forum content required' using errcode = '22023';
  end if;

  perform pg_catalog.pg_advisory_xact_lock(
    pg_catalog.hashtextextended('knowledge-author:' || auth.uid()::text, 0)
  );
  select * into thread from public.forum_threads
  where id = target_thread for update;
  if not found or not private.can_read_forum(target_thread) then
    raise exception 'Forum edit denied' using errcode = '42501';
  end if;
  if thread.locked or thread.archived then
    raise exception 'Discussion is locked or archived' using errcode = '42501';
  end if;

  select * into post from public.forum_posts
  where id = p_post_id and thread_id = target_thread for update;
  if not found or post.author_id <> auth.uid() or post.deleted_at is not null then
    raise exception 'Forum edit denied' using errcode = '42501';
  end if;
  if p_expected_version is distinct from post.version then
    raise exception 'Forum version conflict; reload before saving' using errcode = '40001';
  end if;
  if (
    select count(*) from public.forum_post_revisions
    where editor_id = auth.uid() and created_at > clock_timestamp() - interval '1 minute'
  ) >= 20 then
    raise exception 'Forum edit rate limit reached' using errcode = '54000';
  end if;

  insert into public.forum_post_revisions(post_id, version, editor_id, previous_content)
    values (post.id, post.version, auth.uid(), post.content);
  update public.forum_posts
  set content = p_content, content_text = plain, version = version + 1, edited_at = clock_timestamp()
  where id = post.id;
  update public.forum_threads set updated_at = clock_timestamp() where id = target_thread;
end;
$$;

create or replace function private.delete_forum_post(p_post_id uuid)
returns void language plpgsql security definer set search_path = '' as $$
declare
  target_thread uuid;
  post public.forum_posts;
  thread public.forum_threads;
  moderator boolean := private.has_permission('forum.moderate');
begin
  select fp.thread_id into target_thread from public.forum_posts fp
  where fp.id = p_post_id and (fp.author_id = auth.uid() or moderator);
  if not found or not private.can_read_forum(target_thread) then
    raise exception 'Forum delete denied' using errcode = '42501';
  end if;

  select * into thread from public.forum_threads
  where id = target_thread for update;
  if not found or not private.can_read_forum(target_thread) then
    raise exception 'Forum delete denied' using errcode = '42501';
  end if;
  if (thread.locked or thread.archived) and not moderator then
    raise exception 'Discussion is locked or archived' using errcode = '42501';
  end if;

  select * into post from public.forum_posts
  where id = p_post_id and thread_id = target_thread for update;
  if not found or (post.author_id <> auth.uid() and not moderator) then
    raise exception 'Forum delete denied' using errcode = '42501';
  end if;
  if post.deleted_at is not null then
    return;
  end if;

  insert into public.forum_post_revisions(post_id, version, editor_id, previous_content)
    values (post.id, post.version, auth.uid(), post.content);
  update public.forum_posts
  set content = '{"type":"doc","content":[{"type":"paragraph"}]}'::jsonb,
      content_text = '', version = version + 1, deleted_at = clock_timestamp()
  where id = post.id;
  update public.forum_threads
  set accepted_post_id = case when accepted_post_id = post.id then null else accepted_post_id end,
      updated_at = clock_timestamp()
  where id = target_thread;
  insert into public.audit_events(actor_id, action, resource_id, details)
    values (auth.uid(), 'forum.post_deleted', post.id, jsonb_build_object('thread_id', target_thread));
end;
$$;

-- An unresolved case must remain reachable even after 200 newer reports have
-- been handled. Show the oldest open cases first and retain recent history.
create or replace function private.forum_reports()
returns table(
  id uuid, post_id uuid, thread_id uuid, reason text,
  status text, reporter_name text, created_at timestamptz
) language sql stable security definer set search_path = '' as $$
  select r.id, r.post_id, p.thread_id, r.reason, r.status, u.display_name, r.created_at
  from public.forum_reports r
  join public.forum_posts p on p.id = r.post_id
  join public.profiles u on u.id = r.reporter_id
  where private.knowledge_staff()
    and (r.reporter_id = auth.uid() or private.has_permission('forum.moderate'))
  order by (r.status = 'open') desc,
           case when r.status = 'open' then r.created_at end,
           r.created_at desc, r.id
  limit 200;
$$;

commit;
