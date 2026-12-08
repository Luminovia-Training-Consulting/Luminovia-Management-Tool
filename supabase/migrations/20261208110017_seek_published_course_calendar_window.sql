begin;

-- The scalar timestamp operators can use this index under RLS. PostgreSQL
-- cannot push the non-leakproof range overlap operator into the existing GiST.
create index course_sessions_calendar_window_idx on public.course_sessions
  using gist (ends_at extensions.gist_timestamptz_ops, starts_at extensions.gist_timestamptz_ops);

-- Keep the caller's independent course, session, template, organisation and topic policies.
create function public.calendar_course_runs(
  p_from timestamptz, p_to timestamptz, p_after_id uuid default null
)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
declare
  page_size constant integer := 250;
begin
  if p_from is null or p_to is null or not isfinite(p_from) or not isfinite(p_to)
    or p_to <= p_from or p_to - p_from > interval '93 days' then
    raise exception 'Invalid course calendar window' using errcode = '22023';
  end if;

  return (
    with window_sessions as materialized (
      select session.id, session.course_run_id, session.starts_at, session.ends_at
      from public.course_sessions session
      where session.ends_at > p_from and session.starts_at < p_to
        and (p_after_id is null or session.course_run_id > p_after_id)
    ), window_runs as materialized (
      select run.id, run.template_id, run.organisation_id
      from (select distinct course_run_id from window_sessions) candidate
      join public.course_runs run on run.id = candidate.course_run_id
      where run.published and run.archived_at is null
      order by run.id
      limit page_size + 1
    ), page as materialized (
      select * from window_runs order by id limit page_size
    ), page_sessions as (
      select session.course_run_id, jsonb_agg(jsonb_build_object(
        'id', session.id, 'starts_at', session.starts_at, 'ends_at', session.ends_at
      ) order by session.starts_at, session.id) as items
      from window_sessions session
      join page on page.id = session.course_run_id
      group by session.course_run_id
    )
    select jsonb_build_object(
      'items', coalesce(jsonb_agg(jsonb_build_object(
        'id', page.id, 'template_id', page.template_id, 'organisation_id', page.organisation_id,
        'course_sessions', page_sessions.items,
        -- Match the REST embeds' null metadata and empty to-many relationships
        -- when the current caller cannot see a related row.
        'course_templates', (select jsonb_build_object(
          'title', template.title, 'course_template_topics', coalesce((
            select jsonb_agg(jsonb_build_object('topics', case when topic.id is not null then
              jsonb_build_object('id', topic.id, 'label_de', topic.label_de, 'label_en', topic.label_en)
            end) order by link.topic_id)
            from public.course_template_topics link
            left join public.topics topic on topic.id = link.topic_id
            where link.template_id = template.id
          ), '[]'::jsonb)) from public.course_templates template where template.id = page.template_id),
        'organisations', (select jsonb_build_object('name', organisation.name)
                         from public.organisations organisation where organisation.id = page.organisation_id)
      ) order by page.id), '[]'::jsonb),
      'next_after', case when (select count(*) from window_runs) > page_size then (
        select id from page order by id desc limit 1
      ) end
    )
    from page join page_sessions on page_sessions.course_run_id = page.id
  );
end;
$$;
revoke all on function public.calendar_course_runs(timestamptz, timestamptz, uuid) from public, anon, authenticated, service_role;
grant execute on function public.calendar_course_runs(timestamptz, timestamptz, uuid) to authenticated;

notify pgrst, 'reload schema';
commit;
