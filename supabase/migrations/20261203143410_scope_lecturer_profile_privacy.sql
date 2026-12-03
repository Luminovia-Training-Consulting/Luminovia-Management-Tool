begin;

-- Basic staff directory access does not grant access to another teacher's
-- assignments or course reviews. Company accounts stay within current tenant
-- memberships even when they also hold a teaching or management role.
create or replace function private.can_read_profile_course(
  p_lecturer_id uuid, p_run_id uuid
) returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select private.actor_active() and exists (
    select 1
    from public.course_runs run
    where run.id = p_run_id
      and private.company_premium_enabled(run.organisation_id)
      and case
        when auth.uid() = p_lecturer_id then true
        when private.is_company_account(auth.uid()) then
          private.client_has_organisation(run.organisation_id)
        else private.has_permission('jobs.manage')
          or private.has_permission('courses.manage')
          or private.has_permission('reviews.manage')
          or (
            private.active_company_participant(auth.uid(), run.organisation_id)
            and exists (
              select 1
              from public.course_enrolments enrolment
              where enrolment.user_id = auth.uid()
                and enrolment.course_run_id = run.id
                and enrolment.status in ('enrolled', 'completed')
            )
          )
      end
  );
$$;

-- Only checked projections consume course-history decisions. The result should
-- not be directly callable with an arbitrary person and course pair.
revoke execute on function private.can_read_profile_course(uuid, uuid)
from public, anon, authenticated, service_role;

-- Expertise sharing is intended for authorised company profile views. A
-- peer's general staff-directory access does not expose qualification topics.
-- The company directory and booking projection still check their own scope.
create or replace function private.profile_topics_visible(p_user uuid)
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select private.actor_active() and case
    when p_user = auth.uid() then true
    when private.is_company_account(auth.uid()) then
      exists (
        select 1
        from public.client_organisation_memberships membership
        where membership.user_id = auth.uid()
          and membership.removed_at is null
          and private.client_has_organisation(membership.organisation_id)
      ) and coalesce((
        select visibility.topics_visible
        from private.staff_contact_visibility visibility
        where visibility.user_id = p_user
      ), true)
    else private.has_permission('qualifications.verify')
  end;
$$;

commit;
