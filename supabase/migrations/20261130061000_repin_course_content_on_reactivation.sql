begin;

-- A legacy/completed enrolment can have no pinned version when the course had
-- no published curriculum yet. On reactivation, pin the latest published
-- revision just as for a new enrolment. Existing pins remain immutable.
create or replace function private.pin_course_content_version()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  if new.status in ('enrolled', 'completed')
    and new.course_content_version is null then
    select max(revision.version) into new.course_content_version
    from private.course_content_revisions revision
    where revision.course_run_id = new.course_run_id;
  end if;
  return new;
end;
$$;

commit;
