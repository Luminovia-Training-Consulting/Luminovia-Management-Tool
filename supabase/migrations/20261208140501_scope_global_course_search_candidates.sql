begin;

-- Internal course relationships supply candidates only. The existing per-course
-- ACL still decides admission and the existing customer policy still governs
-- search and output. Dedicated academies also support prospective lecturers.
-- Build course links only for the selected page, and skip chat work after its
-- category has passed in the unchanged search cursor order.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.unified_search_before_course_chat_links(text,text,text,text,uuid,integer)'::regprocedure
  );
  change record;
begin
  for change in select * from (values
    ($old$  literal_pattern text;$old$, $new$  literal_pattern text;
  internal boolean := (select edition from private.installation_identity) = 'internal';
  all_courses boolean := private.has_permission('courses.manage');$new$),
    ($old$  with available as ($old$, $new$  with related_courses as materialized (
    select run.id from public.client_organisation_memberships membership
    join public.course_runs run on run.organisation_id = membership.organisation_id
    where internal and not all_courses and membership.user_id = auth.uid() and membership.removed_at is null
    union
    select job.course_run_id from public.job_claims claim join public.jobs job on job.id = claim.job_id
    where internal and not all_courses and claim.lecturer_id = auth.uid()
      and claim.status = 'confirmed' and job.course_run_id is not null
    union
    select enrolment.course_run_id from public.course_enrolments enrolment
    where internal and not all_courses and enrolment.user_id = auth.uid()
      and enrolment.status in ('enrolled', 'completed')
  ), searchable_courses as (
    select run.id from public.course_runs run where not internal or all_courses
    union all select id from related_courses
  ), available as ($new$),
    ($old$    from private.chat_search_messages(p_query, p_kind) chat$old$, $new$    from private.chat_search_messages(p_query,
      case when p_after_kind > 'chats' then 'courses' else p_kind end) chat$new$),
    ($old$    select run.id, 'courses', template.title, private.visible_course_customer(run.id,coalesce(organisation.name,'')),
      case when private.course_premium_access(run.id)
        then '/courses/' || run.id || '/workspace' else '/courses?run=' || run.id end
    from public.course_runs run
    join public.course_templates template$old$, $new$    select run.id, 'courses', template.title, coalesce(organisation.name, ''), null::text
    from searchable_courses candidate
    join public.course_runs run on run.id = candidate.id
    join public.course_templates template$new$),
    ($old$      and position(p_query in lower(template.title || ' ' || template.description || ' ' || private.visible_course_customer(run.id,coalesce(organisation.name,'')))) > 0$old$,
     $new$      and (position(p_query in lower(template.title || ' ' || template.description || ' ')) > 0
        or position(p_query in lower(template.title || ' ' || template.description || ' ' || private.visible_course_customer(run.id,coalesce(organisation.name,'')))) > 0)$new$),
    ($old$    'id', id, 'kind', kind, 'title', title, 'detail', detail, 'url', url$old$,
     $new$    'id', id, 'kind', kind, 'title', title,
    'detail', case when kind = 'courses' then private.visible_course_customer(id, detail) else detail end,
    'url', case when kind = 'courses' then case when private.course_premium_access(id)
      then '/courses/' || id || '/workspace' else '/courses?run=' || id end else url end$new$)
  ) patch(before_text, after_text)
  loop
    if cardinality(string_to_array(definition, change.before_text)) <> 2 then
      raise exception 'Unexpected global search definition';
    end if;
    definition := replace(definition, change.before_text, change.after_text);
  end loop;
  execute definition;
end;
$migration$;

commit;
