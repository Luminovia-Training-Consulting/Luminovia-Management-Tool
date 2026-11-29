begin;

-- The legacy meeting-link RPC always uses the Luminovia-hosted meeting mode.
-- Keep its response compatible with the shared result contract even when
-- company_platform is false; the four-argument internal RPC handles company
-- platform selection separately.
create or replace function public.set_course_meeting_link(
  p_run_id uuid,
  p_url text,
  p_expected_version integer
)
returns jsonb
language sql
security invoker
set search_path = ''
as $$
  select private.set_course_meeting_link(p_run_id, p_url, p_expected_version)
    || jsonb_build_object('company_platform', false);
$$;

notify pgrst, 'reload schema';
commit;
