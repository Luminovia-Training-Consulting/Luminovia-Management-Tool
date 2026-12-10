begin;

-- Resolve a picker bookmark using the existing exact course authorization.
-- The original one-argument response stays small for other course links.
create function private.course_workspace_navigation(p_run_id uuid, p_include_syllabus boolean)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  navigation jsonb := private.course_workspace_navigation(p_run_id);
  selected_course jsonb;
begin
  select jsonb_build_object(
    'id', run.id,
    'title', template.title,
    'time_zone', run.time_zone,
    'starts_at', (select session.starts_at from public.course_sessions session
                  where session.course_run_id = run.id order by session.starts_at limit 1),
    'organisation_name', case when private.can_read_course_customer(run.id) then organisation.name end
  ) || case when p_include_syllabus then jsonb_build_object('syllabus', template.syllabus)
       else '{}'::jsonb end
  into selected_course
  from public.course_runs run
  join public.course_templates template on template.id = run.template_id
  left join public.organisations organisation on organisation.id = run.organisation_id
  where run.id = p_run_id and run.archived_at is null;

  if selected_course is null then
    raise exception 'Course unavailable' using errcode = '42501';
  end if;
  return navigation || jsonb_build_object('course', selected_course);
end;
$$;

create function public.course_workspace_navigation(p_run_id uuid, p_include_syllabus boolean)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_workspace_navigation(p_run_id, p_include_syllabus);
$$;

revoke all on function private.course_workspace_navigation(uuid, boolean),
  public.course_workspace_navigation(uuid, boolean) from public, anon, authenticated, service_role;
grant execute on function private.course_workspace_navigation(uuid, boolean),
  public.course_workspace_navigation(uuid, boolean) to authenticated;

notify pgrst, 'reload schema';
commit;
