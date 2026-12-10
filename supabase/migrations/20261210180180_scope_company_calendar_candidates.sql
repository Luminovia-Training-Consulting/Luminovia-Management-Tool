begin;

-- Start shared-template ownership checks with the caller's memberships. The
-- template must still have a run for that company and no run whose company differs.
create or replace function private.can_read_course_template(p_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select private.actor_active() and exists (
    select 1 from public.course_templates template where template.id = p_id and (
      private.has_permission('courses.manage')
      or private.lms_client_has_organisation(template.owner_organisation_id)
      or (template.owner_organisation_id is null and exists (
        select 1 from public.client_organisation_memberships membership
        where membership.user_id = auth.uid() and membership.removed_at is null
          and private.lms_client_has_organisation(membership.organisation_id)
          and exists (
            select 1 from public.course_runs own_run where own_run.template_id = template.id
              and own_run.organisation_id = membership.organisation_id
          )
          and not exists (
            select 1 from public.course_runs other_run where other_run.template_id = template.id
              and other_run.organisation_id is distinct from membership.organisation_id
          )
      ))
      or exists (
        select 1 from public.course_runs run where run.template_id = template.id
          and (template.owner_organisation_id is null or run.organisation_id = template.owner_organisation_id)
          and (
            ((select edition from private.installation_identity) <> 'internal' and private.can_read_course_run(run.id))
            or ((select private.lecturer_actor()) and (
              private.course_has_current_teacher(run.id)
              or (not private.has_role(array['client']) and private.can_read_course_run(run.id))
            ))
          )
      )
    )
  );
$$;

create or replace function public.calendar_course_runs(
  p_from timestamptz, p_to timestamptz, p_after_id uuid default null
)
returns jsonb language plpgsql stable security invoker
set search_path = '' as $$
declare
  page_size constant integer := 250;
  company_ids uuid[];
begin
  if p_from is null or p_to is null or not isfinite(p_from) or not isfinite(p_to)
    or p_to <= p_from or p_to - p_from > interval '93 days' then
    raise exception 'Invalid course calendar window' using errcode = '22023';
  end if;

  -- Only accounts whose course access comes from company membership can
  -- restrict the session search this way. The invoker's row policies still
  -- apply to all runs, sessions and related metadata.
  if not (private.has_permission('courses.manage')
    or private.lecturer_actor() or private.participant_actor()) then
    select array(select distinct membership.organisation_id
      from public.client_organisation_memberships membership
      where membership.user_id = auth.uid() and membership.removed_at is null
        and private.lms_client_has_organisation(membership.organisation_id)
    ) into company_ids;

    if cardinality(company_ids) = 0 then
      return jsonb_build_object('items', '[]'::jsonb, 'next_after', null);
    end if;
  end if;

  return (
    with window_sessions as materialized (
      select session.id, session.course_run_id, session.starts_at, session.ends_at
      from public.course_sessions session
      where company_ids is null
        and session.ends_at > p_from and session.starts_at < p_to
        and (p_after_id is null or session.course_run_id > p_after_id)
      union all
      select slot.id, run.id, slot.starts_at, slot.ends_at
      from unnest(company_ids) as company(id)
      -- Keep the company and run lookups parameterized so the planner can
      -- use their indexes before the per-row security checks.
      cross join lateral (
        select candidate.id from public.course_runs candidate
        where candidate.organisation_id = company.id
          and candidate.organisation_id is not null
          and candidate.published and candidate.archived_at is null
          and (p_after_id is null or candidate.id > p_after_id)
        offset 0
      ) run
      cross join lateral (
        select session.id, session.starts_at, session.ends_at
        from public.course_sessions session
        where session.course_run_id = run.id
          and session.ends_at > p_from and session.starts_at < p_to
        offset 0
      ) slot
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

notify pgrst, 'reload schema';
commit;
