begin;

-- Preserve the company directory and profile contract while keeping course-level
-- feedback tenant-scoped. The existing invoker wrapper and grants stay in place.
create or replace function private.company_lecturer_feedback(
  p_user_id uuid, p_search text, p_after uuid
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  result jsonb;
begin
  if not coalesce(private.actor_active() and private.has_role(array['client']), false)
    or (select edition from private.installation_identity) is distinct from 'internal'
    or not exists (
      select 1 from public.client_organisation_memberships membership
      join public.organisations organisation on organisation.id = membership.organisation_id
      where membership.user_id = auth.uid() and membership.removed_at is null
        and organisation.archived_at is null
    ) then raise insufficient_privilege; end if;
  if p_search is null or char_length(p_search) > 100 or (p_user_id is not null and p_search <> '') then
    raise invalid_parameter_value;
  end if;

  if p_user_id is null then
    with page as materialized (
      select profile.id, profile.display_name
      from public.profiles profile
      where (p_after is null or profile.id > p_after)
        and private.lecturer_user(profile.id)
        and (p_search = '' or strpos(lower(profile.display_name), lower(p_search)) > 0)
      order by profile.id limit 26
    ), visible as (select * from page order by id limit 25)
    select jsonb_build_object(
      'lecturers', coalesce(jsonb_agg(to_jsonb(visible) order by display_name, id), '[]'::jsonb),
      'next', case when (select count(*) from page) > 25 then (select id from visible order by id desc limit 1) end
    ) into result from visible;
    return result;
  end if;

  if not private.lecturer_user(p_user_id) then raise insufficient_privilege; end if;
  -- Directory identity and the approved profile summary can be browsed without
  -- a booking. Individual scores are restricted to the caller's current tenants
  -- before keyset pagination, independently of any supplied lecturer or cursor.
  with caller_companies as materialized (
    select membership.organisation_id
    from public.client_organisation_memberships membership
    join public.organisations organisation on organisation.id = membership.organisation_id
    where membership.user_id = auth.uid() and membership.removed_at is null
      and organisation.archived_at is null
  ), source_scores as (
    select evaluation.id, evaluation.rater_role, evaluation.score
    from private.course_evaluations evaluation
    join public.course_runs run on run.id = evaluation.run_id and run.archived_at is null
    join caller_companies company on company.organisation_id = run.organisation_id
    where evaluation.subject_id = p_user_id and evaluation.subject_kind = 'lecturer'
      and (p_after is null or evaluation.id > p_after)
      and private.course_evaluation_completed(run.id)
      and not private.deletion_row_fenced('public.course_runs', to_jsonb(run))
    union all
    select review.id, 'learner', review.rating
    from public.course_reviews review
    join public.course_runs run on run.id = review.course_run_id and run.archived_at is null
    join caller_companies company on company.organisation_id = run.organisation_id
    join public.course_enrolments enrolment on enrolment.course_run_id = run.id
      and enrolment.user_id = review.reviewer_id and enrolment.status = 'completed'
    where review.lecturer_id = p_user_id and review.deleted_at is null and not review.hidden
      and (p_after is null or review.id > p_after)
      and private.course_evaluation_completed(run.id)
      and not private.deletion_row_fenced('public.course_runs', to_jsonb(run))
      and not exists (
        select 1 from private.course_evaluations evaluation
        where evaluation.run_id = review.course_run_id and evaluation.user_id = review.reviewer_id
          and evaluation.rater_role = 'learner' and evaluation.subject_kind = 'lecturer'
          and evaluation.subject_id = review.lecturer_id
      )
  ), page as materialized (
    select * from source_scores order by id limit 26
  ), visible as (select * from page order by id limit 25)
  select jsonb_build_object(
    'lecturer', (select jsonb_build_object('id', profile.id, 'display_name', profile.display_name,
      'teaching_minutes', private.lecturer_delivery_minutes(p_user_id))
      from public.profiles profile where profile.id = p_user_id),
    'qualifications', coalesce((
      select jsonb_agg(jsonb_build_object('id', topic.id, 'label_de', topic.label_de, 'label_en', topic.label_en)
        order by topic.label_de, topic.id)
      from public.lecturer_topics qualification join public.topics topic on topic.id = qualification.topic_id
      where qualification.user_id = p_user_id and qualification.verified
        and private.profile_topics_visible(p_user_id)
        and (qualification.valid_until is null or qualification.valid_until > statement_timestamp())
    ), '[]'::jsonb),
    'reviews', coalesce((select jsonb_agg(to_jsonb(visible) order by id) from visible), '[]'::jsonb),
    'next', case when (select count(*) from page) > 25 then (select id from visible order by id desc limit 1) end
  ) into result;
  return result;
end;
$$;

notify pgrst, 'reload schema';
commit;
