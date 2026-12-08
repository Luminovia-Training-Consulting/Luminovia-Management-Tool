begin;

-- Keep the catalogue's template links within the same scope as templates_read.
-- As this function bypasses RLS, apply the run visibility and own current
-- Premium enrolment conditions explicitly alongside template ownership.
create or replace function private.taxonomy_catalogue(
  p_search text default '', p_kind text default '',
  p_include_archived boolean default false
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active() then
    raise exception 'Active login required' using errcode = '42501';
  end if;
  if length(coalesce(p_search, '')) > 120 or p_kind is null
    or p_kind not in ('', 'topic', 'tool', 'language') or p_include_archived is null
  then
    raise exception 'Invalid catalogue filters' using errcode = '22023';
  end if;
  if p_include_archived and not private.has_permission('taxonomy.manage') then
    raise exception 'taxonomy.manage required' using errcode = '42501';
  end if;

  return coalesce((
    select jsonb_agg(to_jsonb(topic) order by topic.label_de, topic.id)
    from (
      select t.*, coalesce((
        select jsonb_agg(jsonb_build_object('id', c.id, 'title', c.title) order by c.title, c.id)
        from public.course_template_topics ct
        join public.course_templates c on c.id = ct.template_id
        where ct.topic_id = t.id
          and (private.can_read_course_template(c.id) or exists (
            select 1
            from public.course_runs run
            join public.course_enrolments enrolment on enrolment.course_run_id = run.id
            where run.template_id = c.id
              and (c.owner_organisation_id is null or run.organisation_id = c.owner_organisation_id)
              and private.can_read_course_run(run.id)
              and private.course_premium_access(run.id)
              and enrolment.user_id = auth.uid()
              and enrolment.status in ('enrolled', 'completed')
          ))
      ), '[]'::jsonb) related_courses
      from public.topics t
      where (p_include_archived or t.archived_at is null)
        and (p_kind = '' or t.kind = p_kind)
        and (coalesce(p_search, '') = ''
          or strpos(lower(t.label_de), lower(p_search)) > 0
          or strpos(lower(t.label_en), lower(p_search)) > 0
          or exists (select 1 from unnest(t.aliases) alias where strpos(lower(alias), lower(p_search)) > 0))
      order by t.label_de, t.id
      limit 500
    ) topic
  ), '[]'::jsonb);
end;
$$;

commit;
