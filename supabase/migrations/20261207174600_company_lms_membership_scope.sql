begin;

-- Keep the role/membership rule for business operations and signed Academy installations.
-- The internal LMS company privilege has a single active tenant. Managers, assigned
-- instructors and enrolled learners continue through their own authorisation branches.
create index client_memberships_current_user_company
  on public.client_organisation_memberships(user_id, organisation_id) where removed_at is null;

-- This private predicate can check the recipient of a course event as well as the
-- current session. Only owner-executed functions may supply an arbitrary user.
create function private.lms_company_membership_matches(p_user_id uuid, p_organisation_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select case when exists (
    select 1 from private.installation_identity where edition = 'internal'
  ) then (
    select count(*) = 1 and coalesce(bool_and(current_companies.organisation_id = p_organisation_id), false)
    from (
      select membership.organisation_id
      from public.client_organisation_memberships membership
      join public.organisations org on org.id = membership.organisation_id and org.archived_at is null
      where membership.user_id = p_user_id and membership.removed_at is null
      limit 2
    ) current_companies
  ) else true end
$$;
revoke all on function private.lms_company_membership_matches(uuid,uuid) from public, anon, authenticated, service_role;

create function private.lms_client_has_organisation(p_organisation_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select private.client_has_organisation(p_organisation_id)
    and private.lms_company_membership_matches(auth.uid(), p_organisation_id)
$$;
revoke all on function private.lms_client_has_organisation(uuid) from public, anon, authenticated, service_role;
grant execute on function private.lms_client_has_organisation(uuid) to authenticated;

-- Class tools also serve staff with job or organisation administration. Keep those
-- rights, without altering job dispatch authorisation or company integration tokens.
create function private.company_lms_class_allowed(p_organisation_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select private.company_dispatch_allowed(p_organisation_id) and (
    private.has_permission('jobs.manage') or private.has_permission('organisations.manage')
    or private.lms_client_has_organisation(p_organisation_id)
  )
$$;
revoke all on function private.company_lms_class_allowed(uuid) from public, anon, authenticated, service_role;
grant execute on function private.company_lms_class_allowed(uuid) to authenticated;

-- Pin each replacement to an existing signature and call expression. An unexpected
-- migration baseline aborts the transaction instead of partially applying the scope.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.course_workspace_context_for_package(uuid,boolean)', 'private.client_has_organisation(run_row.organisation_id)', 'private.lms_client_has_organisation(run_row.organisation_id)', 1),
    ('private.my_course_workspaces()', 'private.client_has_organisation(run.organisation_id)', 'private.lms_client_has_organisation(run.organisation_id)', 1),
    ('private.search_course_materials(uuid,text,text,integer)', 'private.client_has_organisation(run.organisation_id)', 'private.lms_client_has_organisation(run.organisation_id)', 1),
    ('private.can_manage_hidden_company_course_material(private.course_resources)', 'private.client_has_organisation(run.organisation_id)', 'private.lms_client_has_organisation(run.organisation_id)', 1),
    ('private.company_participant_access(uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.company_participants(uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.require_internal_company_participant_manager(uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.company_participant_profile(uuid,uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.reserve_company_participant_invitation(uuid,text,text,uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.request_company_participant_link(uuid,text,uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.reserve_company_participant_link(uuid,text,uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.remove_company_participant(uuid,uuid,integer,uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.learning_program_manager(uuid)', 'private.client_has_organisation(p_org)', 'private.lms_client_has_organisation(p_org)', 1),
    ('private.learning_programs(uuid,uuid,text)',
      'if not found or not private.standard_lms_read_enabled(selected.organisation_id) then',
      'if not found or (p_organisation_id is not null and selected.organisation_id is distinct from p_organisation_id) or not private.standard_lms_read_enabled(selected.organisation_id) then', 1),
    ('private.learning_programs(uuid,uuid,text)',
      'where private.standard_lms_read_enabled(org.id) and (',
      'where (p_organisation_id is null or org.id = p_organisation_id) and private.standard_lms_read_enabled(org.id) and (', 1),
    ('private.learning_analytics_access()', 'private.client_has_organisation(org.id)', 'private.lms_client_has_organisation(org.id)', 2),
    ('private.learning_analytics_report(text,date,date,uuid,text,text,integer)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.course_instructor_rating_overview(uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.course_lesson_log_item(uuid,text,boolean)', 'private.client_has_organisation(run.organisation_id)', 'private.lms_client_has_organisation(run.organisation_id)', 1),
    ('private.course_lesson_log_list(text,timestamp with time zone,uuid,integer,uuid)', 'private.client_has_organisation(run.organisation_id)', 'private.lms_client_has_organisation(run.organisation_id)', 1),
    ('private.notify_course_workspace_change()',
      'where allow_clients and course.id = run_id and membership.removed_at is null',
      'where allow_clients and course.id = run_id and membership.removed_at is null and private.lms_company_membership_matches(membership.user_id, course.organisation_id)', 1),
    ('private.company_course_chat_reader(uuid)', 'private.client_has_organisation(run.organisation_id)', 'private.lms_client_has_organisation(run.organisation_id)', 1),
    ('private.can_access_chat_room(uuid)', 'private.client_has_organisation(run.organisation_id)', 'private.lms_client_has_organisation(run.organisation_id)', 1),
    ('private.course_review_actor_allowed(uuid)', 'private.client_has_organisation(r.organisation_id)', 'private.lms_client_has_organisation(r.organisation_id)', 1),
    ('private.readiness_snapshot_for_start(uuid,boolean)', 'private.client_has_organisation(r.organisation_id)', 'private.lms_client_has_organisation(r.organisation_id)', 1),
    ('private.company_lms_activation(uuid)', 'private.client_has_organisation(p_organisation_id)', 'private.lms_client_has_organisation(p_organisation_id)', 1),
    ('private.company_class_directory(uuid)', 'private.company_dispatch_allowed(p_organisation_id)', 'private.company_lms_class_allowed(p_organisation_id)', 1),
    ('private.save_company_dispatch_class(uuid,uuid,text,text)', 'private.company_dispatch_allowed(p_organisation_id)', 'private.company_lms_class_allowed(p_organisation_id)', 2),
    ('private.add_company_class_note(uuid,text,uuid)', 'private.company_dispatch_allowed(company_id)', 'private.company_lms_class_allowed(company_id)', 2),
    ('private.class_feedback(uuid,uuid,uuid)', 'private.company_dispatch_allowed(class_row.organisation_id)', 'private.company_lms_class_allowed(class_row.organisation_id)', 1)
  ) edits(signature, before_call, after_call, expected_count) loop
    definition := pg_catalog.pg_get_functiondef(patch.signature::regprocedure);
    if cardinality(string_to_array(definition, patch.before_call)) - 1 <> patch.expected_count then
      raise exception 'Unexpected LMS company guard in %', patch.signature;
    end if;
    execute replace(definition, patch.before_call, patch.after_call);
  end loop;
end
$migration$;

commit;
