begin;

-- Keep the named share and its receipt while checking the recipient's live
-- teaching authority at the point where a revision or evidence is read.
create or replace function private.learning_portfolio_current_teacher(p_course_id uuid, p_teacher_id uuid)
returns boolean language sql stable strict set search_path = '' as $$
  select private.course_has_current_teacher(p_course_id, p_teacher_id);
$$;

commit;
