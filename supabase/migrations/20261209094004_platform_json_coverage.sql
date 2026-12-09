begin;

-- Platform names map to the native reviewed deletion registry. Types without
-- a native deletion workflow continue to use their own archiving rules.
create function private.platform_json_deletion_kind(p_kind text) returns text
language sql immutable set search_path = '' as $$
  select case p_kind
    when 'company' then 'organisation'
    when 'company_contact' then 'organisation_contact'
    when 'course_template' then 'course_template'
    when 'course_run' then 'course_run'
    when 'job' then 'job'
    when 'calendar_personal' then 'personal_event'
    when 'calendar_availability' then 'availability'
    when 'calendar_global' then 'global_event'
    when 'taxonomy_topic' then 'topic'
    when 'announcement_draft' then 'announcement'
  end
$$;

-- Extend only the closed routes and their permitted target shapes. The
-- existing plan continues to own ordering, rollback and retry receipts.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.platform_json_family(text)'::regprocedure,
      $old$    when p_kind in ('calendar_personal', 'calendar_availability', 'calendar_global') then 'calendar'$old$,
      $new$    when p_kind in ('calendar_personal', 'calendar_availability', 'calendar_global') then 'calendar'
    when p_kind in ('course_teaching_outline', 'course_readiness', 'course_exam_configuration',
      'course_quiz_draft', 'course_curriculum_draft') then 'course_tools'
    when p_kind in ('training_venue', 'training_delivery', 'company_dispatch_settings', 'work_template',
      'training_operational_preset') then 'operations'
    when p_kind in ('notification_preferences', 'contact_visibility', 'ui_preferences', 'calendar_colors',
      'dashboard_preferences', 'attention_preferences', 'profile_topic_preferences', 'delivery_preferences',
      'announcement_publication') then 'preferences'$new$),
    ('private.validate_platform_json_plan(jsonb,boolean)'::regprocedure,
      $old$  keys text[] := '{}';$old$,
      $new$  keys text[] := array[]::text[];$new$),
    ('private.run_platform_json_plan(jsonb,uuid,uuid,boolean,jsonb)'::regprocedure,
      $old$  results jsonb := '[]';
  receipts jsonb := '[]';
  created jsonb := '{}';
  created_course_revisions jsonb := '{}';$old$,
      $new$  results jsonb := '[]'::jsonb;
  receipts jsonb := '[]'::jsonb;
  created jsonb := '{}'::jsonb;
  created_course_revisions jsonb := '{}'::jsonb;$new$),
    ('private.validate_platform_json_plan(jsonb,boolean)'::regprocedure,
      $old$          'chat_retention', 'lecturer_compensation_policy', 'notification_channels', 'course_chat_protection'))$old$,
      $new$          'chat_retention', 'lecturer_compensation_policy', 'notification_channels', 'course_chat_protection',
          'notification_preferences', 'contact_visibility', 'ui_preferences', 'calendar_colors', 'dashboard_preferences',
          'attention_preferences', 'profile_topic_preferences', 'delivery_preferences'))$new$),
    ('private.validate_platform_json_plan(jsonb,boolean)'::regprocedure,
      $old$      or (operation_action = 'delete' and (operation_count <> 1 or operation_kind not in (
        'company', 'company_contact', 'course_template', 'course_run', 'job',
        'calendar_personal', 'calendar_availability', 'calendar_global'))) then$old$,
      $new$      or (operation_action = 'delete' and (operation_count <> 1
        or private.platform_json_deletion_kind(operation_kind) is null)) then$new$),
    ('private.run_platform_json_plan(jsonb,uuid,uuid,boolean,jsonb)'::regprocedure,
      $old$        when 'settings' then native_result := private.platform_json_settings(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);$old$,
      $new$        when 'settings' then native_result := private.platform_json_settings(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);
        when 'course_tools' then native_result := private.platform_json_course_tools(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);
        when 'operations' then native_result := private.platform_json_operations(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);
        when 'preferences' then native_result := private.platform_json_preferences(operation_action, operation_kind,
          target_id, target_revision, operation_values, operation_request);$new$),
    ('private.platform_json_deletion(text,text,uuid,text,jsonb,uuid)'::regprocedure,
      $old$  native_kind text := case p_kind
    when 'company' then 'organisation'
    when 'company_contact' then 'organisation_contact'
    when 'course_template' then 'course_template'
    when 'course_run' then 'course_run'
    when 'job' then 'job'
    when 'calendar_personal' then 'personal_event'
    when 'calendar_availability' then 'availability'
    when 'calendar_global' then 'global_event'
  end;$old$,
      $new$  native_kind text := private.platform_json_deletion_kind(p_kind);$new$)
  ) as patches(signature, old_source, new_source)
  loop
    definition := pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition, patch.old_source)) <> 2 then
      raise exception 'Unexpected platform JSON coverage anchor in %', patch.signature;
    end if;
    execute replace(definition, patch.old_source, patch.new_source);
  end loop;
end;
$migration$;

-- Search a small projected name/ID directory using the same account and
-- resource permissions as the corresponding native editors. No directory
-- row contains the work template, contact, venue, or announcement body.
create function private.platform_json_targets(p_kind text, p_query text, p_after_id uuid, p_limit integer)
returns jsonb language plpgsql stable security definer set search_path = '' set timezone = 'UTC' as $$
declare
  search_for text := lower(btrim(coalesce(p_query, '')));
  page_size integer := coalesce(p_limit, 20);
  result jsonb;
begin
  perform private.require_catalogue_json_actor();
  if p_kind is null or p_kind not in ('company', 'company_lms', 'company_dispatch_settings',
    'course_template', 'course_run', 'job', 'lecturer', 'taxonomy_topic', 'company_class', 'company_contact',
    'learning_program', 'training_venue', 'work_template', 'training_operational_preset',
    'announcement_draft', 'announcement_publication')
    or coalesce(length(p_query), 0) > 120 or page_size not between 1 and 50 then
    raise invalid_parameter_value using message = 'Invalid platform JSON target search';
  end if;

  with candidates(id, label) as (
    select organisation.id, organisation.name from public.organisations organisation
    where case p_kind
      when 'company' then private.has_permission('organisations.manage')
      when 'company_lms' then organisation.archived_at is null and
        (private.company_lms_activation_staff() or private.client_has_organisation(organisation.id))
      when 'company_dispatch_settings' then private.company_dispatch_allowed(organisation.id)
      else false end
    union all
    select template.id, template.title from public.course_templates template
    where p_kind = 'course_template' and private.has_permission('courses.manage')
    union all
    select run.id, template.title || coalesce(' · ' || to_char(first_slot.starts_at, 'YYYY-MM-DD'), '')
    from public.course_runs run join public.course_templates template on template.id = run.template_id
    left join lateral (
      select slot.starts_at from public.course_sessions slot where slot.course_run_id = run.id
      order by slot.starts_at, slot.id limit 1
    ) first_slot on true
    where p_kind = 'course_run' and private.has_permission('courses.manage')
    union all
    select job.id, job.title from public.jobs job
    where p_kind = 'job' and private.job_direct_edit_allowed()
    union all
    select profile.id, coalesce(nullif(btrim(profile.display_name), ''), profile.id::text)
    from public.profiles profile
    where p_kind = 'lecturer' and private.has_permission('users.manage')
      and private.lecturer_user(profile.id) and private.account_target_manageable(profile.id)
    union all
    select topic.id, concat_ws(' / ', topic.label_de, nullif(topic.label_en, topic.label_de))
    from public.topics topic where p_kind = 'taxonomy_topic' and private.has_permission('taxonomy.manage')
    union all
    select class.id, class.name from private.course_classes class
    where p_kind = 'company_class' and private.company_lms_class_allowed(class.organisation_id)
    union all
    select contact.id, contact.name from public.organisation_contacts contact
    where p_kind = 'company_contact' and private.has_permission('organisations.manage')
    union all
    select programme.id, programme.title from private.learning_programs programme
    where p_kind = 'learning_program' and private.learning_program_manager(programme.organisation_id)
      and private.standard_lms_read_enabled(programme.organisation_id)
    union all
    select venue.id, venue.details->>'name' from private.training_venues venue
    join public.organisations organisation on organisation.id = venue.organisation_id
    where p_kind = 'training_venue' and private.has_permission('courses.manage') and organisation.archived_at is null
    union all
    select template.id, template.title from private.work_task_templates template
    where p_kind = 'work_template' and template.creator_id = auth.uid()
      and (not template.shared or private.has_permission('jobs.manage'))
    union all
    select preset.id, preset.name from private.training_operational_presets preset
    join public.organisations organisation on organisation.id = preset.organisation_id
    where p_kind = 'training_operational_preset' and private.has_permission('courses.manage')
      and organisation.archived_at is null
    union all
    select announcement.id, concat_ws(' / ', draft.title_de, nullif(draft.title_en, draft.title_de))
    from private.portal_announcements announcement
    join private.announcement_revisions draft on draft.id = announcement.draft_revision_id
    where p_kind in ('announcement_draft', 'announcement_publication') and private.has_permission('announcements.manage')
  ), picked as materialized (
    select id, label from candidates
    where (p_after_id is null or id > p_after_id) and label is not null
      and (search_for = '' or strpos(lower(label), search_for) > 0 or strpos(id::text, search_for) > 0)
    order by id limit page_size + 1
  ), page as (
    select id, label from picked order by id limit page_size
  )
  select jsonb_build_object(
    'items', coalesce((select jsonb_agg(jsonb_build_object('id', id, 'label', label) order by id) from page), '[]'::jsonb),
    'next_cursor', case when (select count(*) from picked) > page_size then (select id from page order by id desc limit 1) end
  ) into result;

  return result;
end;
$$;

create function public.platform_json_targets(
  p_kind text, p_query text default null, p_after_id uuid default null, p_limit integer default null
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.platform_json_targets(p_kind, p_query, p_after_id, p_limit)
$$;

revoke all on function private.platform_json_deletion_kind(text),
  private.platform_json_targets(text, text, uuid, integer), public.platform_json_targets(text, text, uuid, integer)
  from public, anon, authenticated, service_role;
grant execute on function private.platform_json_targets(text, text, uuid, integer),
  public.platform_json_targets(text, text, uuid, integer) to authenticated;

notify pgrst, 'reload schema';
commit;
