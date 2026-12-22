-- Align course library pagination, slot/offer lookup, template directory,
-- LMS membership, schedule, and hot foreign-key indexes with native Rust queries.
-- Additive index-only forward migration; zero table or RLS weakening.

begin;

create index if not exists course_runs_library_cursor_idx
  on public.course_runs (created_at desc, id asc);

create index if not exists course_runs_organisation_cursor_idx
  on public.course_runs (organisation_id, created_at desc, id asc)
  where organisation_id is not null;

create index if not exists course_runs_template_cursor_idx
  on public.course_runs (template_id, created_at desc, id asc);

create index if not exists course_sessions_library_slots_idx
  on public.course_sessions (course_run_id, starts_at asc, id asc)
  include (ends_at);

create index if not exists job_sessions_job_starts_at_idx
  on public.job_sessions (job_id, starts_at asc);

create index if not exists jobs_course_run_id_id_idx
  on public.jobs (course_run_id, id asc)
  where course_run_id is not null;

create index if not exists course_templates_owner_id_idx
  on public.course_templates (owner_organisation_id, id asc)
  where owner_organisation_id is not null;

create index if not exists assignment_sessions_lecturer_active_starts_idx
  on public.assignment_sessions (lecturer_id, starts_at asc)
  where released_at is null;

create index if not exists job_sessions_course_session_idx
  on public.job_sessions (course_session_id)
  where course_session_id is not null;

create index if not exists job_claims_contract_idx
  on public.job_claims (contract_id)
  where contract_id is not null;

create index if not exists course_enrolments_run_status_idx
  on public.course_enrolments (course_run_id, status, user_id);

create index if not exists company_participant_memberships_active_user_org_idx
  on private.company_participant_memberships (user_id, organisation_id)
  where status = 'active';

create index if not exists academy_course_instructors_active_instructor_idx
  on private.academy_course_instructors (instructor_id, course_id)
  where released_at is null;

create index if not exists lecturer_topics_topic_idx
  on public.lecturer_topics (topic_id);

create index if not exists invitation_requests_organisation_idx
  on public.invitation_requests (organisation_id)
  where organisation_id is not null;

create index if not exists invitation_requests_auth_user_idx
  on public.invitation_requests (auth_user_id)
  where auth_user_id is not null;

commit;
