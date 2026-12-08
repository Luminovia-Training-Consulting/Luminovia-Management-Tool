begin;

-- Text-exam notices are coalesced per learner and course. Resolve the latest
-- released sitting for that same learner instead of the current open paper.
create or replace function private.lms_grade_notification_target(p_kind text, p_run_id uuid)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
declare
  context jsonb;
  heading text;
  section text;
  sitting integer;
begin
  if p_kind = 'course_weighted_grade_released' then
    if not exists (
      select 1 from private.course_weighted_releases
      where run_id = p_run_id and user_id = auth.uid()
    ) then return null; end if;
    section := 'course-weighted-gradebook';
  elsif p_kind = 'course_text_exam_graded' then
    select review.exam_revision into sitting
    from private.course_text_exam_reviews review
    where review.run_id = p_run_id and review.learner_id = auth.uid()
      and review.released_at is not null
    order by review.released_at desc, review.exam_revision desc, review.revision desc
    limit 1;
    if sitting is null then return null; end if;
    section := case
      when (select edition from private.installation_identity) = 'internal' then 'course-exam-results'
      else 'course-learning'
    end;
  else
    return null;
  end if;

  context := private.course_workspace_context(p_run_id);
  if (context->>'lms_enabled')::boolean is not true or (context->>'learner')::boolean is not true
    then return null; end if;
  select template.title into heading from public.course_runs course
  join public.course_templates template on template.id = course.template_id
  where course.id = p_run_id and course.archived_at is null;
  if not found then return null; end if;
  return jsonb_build_object('title', coalesce(heading, ''),
    'href', '/courses/' || p_run_id || '/workspace' ||
      coalesce('?textExamRevision=' || sitting, '') || '#' || section);
exception when insufficient_privilege then
  return null;
end;
$$;

commit;
