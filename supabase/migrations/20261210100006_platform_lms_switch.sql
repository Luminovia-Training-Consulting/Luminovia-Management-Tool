begin;

-- Keep the installation switch separate from commercial tenant entitlements.
-- An update pauses access without modifying licences, content or assignments.
create table private.platform_lms_settings (
  singleton boolean primary key default true check (singleton) references private.installation_identity(singleton),
  enabled boolean not null default true,
  version integer not null default 0 check (version >= 0)
);

insert into private.platform_lms_settings default values;

alter table private.platform_lms_settings enable row level security;
revoke all on private.platform_lms_settings from public, anon, authenticated, service_role;

create function private.platform_lms_enabled() returns boolean
language sql stable security definer set search_path = '' as $$
  select coalesce((
    select identity.edition <> 'internal' or settings.enabled
    from private.installation_identity identity
    left join private.platform_lms_settings settings using (singleton)
  ), false)
$$;

create function private.require_platform_lms() returns void
language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.platform_lms_enabled() then
    raise insufficient_privilege using message = 'platform_lms_off';
  end if;
end;
$$;

-- Writers share the same row as the global switch. Once OFF commits, a
-- subsequent LMS write cannot complete using an earlier entitlement read.
create function private.lock_platform_lms() returns void
language plpgsql security definer set search_path = '' as $$
begin
  if exists (select 1 from private.installation_identity where edition = 'internal') then
    perform 1 from private.platform_lms_settings where enabled for share;
    if not found then raise insufficient_privilege using message = 'platform_lms_off'; end if;
  end if;
end;
$$;

create function private.platform_lms_settings() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare settings private.platform_lms_settings;
begin
  if not private.has_role(array['admin']) then raise insufficient_privilege; end if;
  select s.* into settings from private.platform_lms_settings s
  join private.installation_identity identity using (singleton)
  where identity.edition = 'internal';
  if not found then raise insufficient_privilege; end if;
  return jsonb_build_object('enabled', settings.enabled, 'version', settings.version);
end;
$$;

create function private.set_platform_lms_enabled(p_enabled boolean, p_expected_version integer)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare settings private.platform_lms_settings;
begin
  if not private.has_role(array['admin']) then raise insufficient_privilege; end if;
  if p_enabled is null or p_expected_version is null or p_expected_version < 0 then
    raise invalid_parameter_value;
  end if;

  perform 1 from public.profiles where id = auth.uid() and active for share;
  if not found then raise insufficient_privilege; end if;
  perform 1 from public.user_roles where user_id = auth.uid() and role in ('admin','owner') for share;
  if not found then raise insufficient_privilege; end if;

  select s.* into settings from private.platform_lms_settings s
  join private.installation_identity identity using (singleton)
  where identity.edition = 'internal' for update of s;
  if not found then raise insufficient_privilege; end if;
  if settings.version <> p_expected_version then
    if settings.enabled = p_enabled and settings.version::bigint = p_expected_version::bigint + 1 then
      return jsonb_build_object('enabled', settings.enabled, 'version', settings.version);
    end if;
    raise serialization_failure using message = 'Platform LMS settings changed';
  end if;

  if settings.enabled <> p_enabled then
    update private.platform_lms_settings
    set enabled = p_enabled, version = version + 1
    where singleton
    returning * into settings;
    insert into public.audit_events(actor_id, action, resource_id, details)
      select auth.uid(), 'platform.lms_changed', identity.installation_id,
        jsonb_build_object('enabled', settings.enabled, 'version', settings.version)
      from private.installation_identity identity;
  end if;
  return jsonb_build_object('enabled', settings.enabled, 'version', settings.version);
end;
$$;

create function public.platform_lms_settings() returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.platform_lms_settings()
$$;

create function public.set_platform_lms_enabled(p_enabled boolean, p_expected_version integer)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.set_platform_lms_enabled(p_enabled, p_expected_version)
$$;

revoke all on function private.platform_lms_enabled(), private.require_platform_lms(), private.lock_platform_lms(),
  private.platform_lms_settings(), private.set_platform_lms_enabled(boolean,integer),
  public.platform_lms_settings(), public.set_platform_lms_enabled(boolean,integer)
from public, anon, authenticated, service_role;
grant execute on function private.platform_lms_settings(), private.set_platform_lms_enabled(boolean,integer),
  public.platform_lms_settings(), public.set_platform_lms_enabled(boolean,integer) to authenticated;

alter function private.admin_audit_actions() rename to admin_audit_actions_before_platform_lms;
create function private.admin_audit_actions() returns text[]
language sql immutable set search_path = '' as $$
  select array(select distinct action from unnest(
    private.admin_audit_actions_before_platform_lms() || array['platform.lms_changed']
  ) action order by action);
$$;
revoke all on function private.admin_audit_actions(), private.admin_audit_actions_before_platform_lms()
from public, anon, authenticated, service_role;

-- Publish only availability booleans. Existing Academy packaging and signed
-- licence access remain independent of this internal installation setting.
create or replace function private.installation_capability_projection()
returns table(
  installation_id uuid,
  edition text,
  licence_status text,
  customer_ready boolean,
  lms_available boolean,
  marketplace_available boolean,
  company_premium_switch_available boolean,
  academy_standard_only boolean
)
language sql stable security definer set search_path = '' as $$
  select identity.installation_id, identity.edition,
    case
      when identity.edition = 'internal' then 'not-required'
      when licence.installation_id is null then 'unlicensed'
      when statement_timestamp() < licence.starts_at then 'scheduled'
      when statement_timestamp() < licence.expires_at then 'active'
      when statement_timestamp() < licence.grace_until then 'grace'
      else 'expired'
    end,
    false,
    identity.edition = 'internal' and settings.enabled is true,
    identity.edition = 'internal',
    identity.edition = 'internal' and settings.enabled is true,
    private.academy_standard_lms_licence()
  from private.installation_identity identity
  left join private.installation_verified_licence licence using (installation_id)
  left join private.platform_lms_settings settings using (singleton);
$$;

-- A current company entitlement also informs legacy assignment schedule
-- validation. Keep that commercial state independent from the LMS switch.
create function private.company_premium_entitled(p_organisation_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select exists (
    select 1 from private.company_premium_settings s
    join public.organisations o on o.id = s.organisation_id
    where o.id = p_organisation_id and o.archived_at is null
      and s.enabled and s.activation
  )
$$;

revoke all on function private.company_premium_entitled(uuid)
from public, anon, authenticated, service_role;

create or replace function private.company_premium_enabled(p_organisation_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select private.platform_lms_enabled() and private.company_premium_entitled(p_organisation_id)
$$;

-- Unversioned core course deliveries continue while queued LMS deliveries
-- are suspended with the company and platform entitlements.
create or replace function private.company_course_webhook_premium_current(p_company uuid,p_version integer)
returns boolean language sql stable set search_path = '' as $$
  select p_version is null or (private.platform_lms_enabled() and exists (
    select 1 from private.company_premium_settings s
    where s.organisation_id = p_company and s.enabled and s.activation and s.version = p_version
  ))
$$;

create or replace function private.standard_lms_read_enabled(p_organisation_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select private.platform_lms_enabled() and exists (
    select 1 from public.organisations
    where id = p_organisation_id and archived_at is null
  ) and (
    (select edition from private.installation_identity) = 'internal'
    or coalesce(private.academy_course_access_status() in ('active', 'grace'), false)
  )
$$;

-- An otherwise valid Standard file is LMS content. This also covers
-- share options, hidden-company metadata and JSON course package materials.
create or replace function private.standard_course_material_version(p_version_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select private.platform_lms_enabled() and exists (
    select 1 from public.document_versions version
    join public.documents document on document.id = version.document_id
    where version.id = p_version_id and document.kind = 'material'
      and version.status = 'clean' and document.deleted_at is null
      and not private.course_document_is_dedicated(document.id)
      and not exists (
        select 1 from private.course_attendance_evidence evidence
        where evidence.version_id = version.id
      )
      and not exists (
        select 1 from private.course_exam_documents exam where exam.version_id = version.id
      )
  );
$$;

-- Contact settings and course dispatch are shared with the business portal.
-- Hide the LMS class catalogue without disabling ordinary contact changes.
create or replace function private.dispatch_classes(p_organisation_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select coalesce(jsonb_agg(jsonb_build_object('id', c.id, 'name', c.name,
    'meeting_url', c.meeting_url) order by lower(c.name), c.id), '[]'::jsonb)
  from private.course_classes c
  where private.platform_lms_enabled() and c.organisation_id = p_organisation_id;
$$;

-- Gate the live private operations that do not already check a company/course
-- LMS entitlement. Preserve the existing signatures, SQL bodies and grants.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.lock_company_premium(uuid)', 'private.lock_platform_lms()'),
    ('private.lock_standard_lms_company(uuid)', 'private.lock_platform_lms()'),
    ('private.set_company_lms_activation(uuid,text,boolean,integer)', 'private.lock_platform_lms()'),
    ('private.set_company_premium(uuid,boolean,integer,uuid)', 'private.lock_platform_lms()'),
    ('private.save_company_dispatch_class(uuid,uuid,text,text)', 'private.lock_platform_lms()'),
    ('private.add_company_class_note(uuid,text,uuid)', 'private.lock_platform_lms()'),
    ('private.sign_course_lesson_log(uuid,integer,timestamptz,timestamptz,text,text,uuid)', 'private.lock_platform_lms()'),
    ('private.retained_company_lms(uuid)', 'private.require_platform_lms()'),
    ('private.inspect_retained_course_attendance(uuid,uuid,text,timestamptz,uuid,uuid)', 'private.require_platform_lms()'),
    ('private.require_retained_course_file_authority(uuid,uuid,text)', 'private.require_platform_lms()'),
    ('private.inspect_company_course_chat(uuid,uuid,text,timestamptz,uuid)', 'private.require_platform_lms()'),
    ('private.company_lms_activation(uuid)', 'private.require_platform_lms()'),
    ('private.course_workspace_catalogue(timestamptz,uuid,text,boolean)', 'private.require_platform_lms()'),
    ('private.search_course_materials(uuid,text,text,integer)', 'private.require_platform_lms()'),
    ('private.learning_analytics_report(text,date,date,uuid,text,text,integer)', 'private.require_platform_lms()'),
    ('private.course_statistics_with_attendance_filter(uuid,uuid,text)', 'private.require_platform_lms()'),
    ('private.course_instructor_rating_overview(uuid)', 'private.require_platform_lms()'),
    ('private.course_lesson_log_list(text,timestamptz,uuid,integer,uuid)', 'private.require_platform_lms()'),
    ('private.course_lesson_log_detail(uuid)', 'private.require_platform_lms()')
  ) rules(signature, guard)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature::regprocedure);
    if strpos(definition, E'\nbegin\n') = 0 then
      raise exception 'Unexpected LMS capability integration point: %', patch.signature;
    end if;
    execute regexp_replace(definition, E'\nbegin\n', E'\nbegin\n  perform ' || patch.guard || E';\n');
  end loop;

  definition := pg_catalog.pg_get_functiondef('private.shared_linked_schedule_editable(uuid)'::regprocedure);
  if strpos(definition, 'private.company_premium_enabled(run.organisation_id)') = 0 then
    raise exception 'Unexpected shared assignment schedule entitlement';
  end if;
  execute replace(definition, 'private.company_premium_enabled(run.organisation_id)',
    'private.company_premium_entitled(run.organisation_id)');

  definition := pg_catalog.pg_get_functiondef('private.learning_analytics_access()'::regprocedure);
  if strpos(definition, 'where private.actor_active()') = 0 then
    raise exception 'Unexpected learning analytics capability projection';
  end if;
  execute regexp_replace(definition, 'where private.actor_active\(\)',
    'where private.actor_active() and private.platform_lms_enabled()');
end;
$migration$;

-- The HTTP boundary denies LMS-only endpoints before any work runs, including
-- draft exports, grading and integration endpoints with independent grants.
-- Shared course summaries, contacts, job editing, readiness and finance remain.
alter function private.require_portal_access() rename to require_portal_access_before_platform_lms;
create function private.require_portal_access()
returns void language plpgsql stable security definer set search_path = '' as $$
declare operation text := split_part(coalesce(current_setting('request.path', true), ''), '/', 3);
begin
  perform private.require_portal_access_before_platform_lms();
  if not private.platform_lms_enabled() and (
    operation ~ '^(course_(assignments?|attendance|chat|class|closeout|competenc(y|ies)|completion|content|curriculum|enrolments?|enrolment_candidates|evaluations?|exam|gradebook|h5p|instructor_rating|lesson_log|lti|material|peer_feedback|questions?|scorm|session_register|statistics|submissions?|text_exam|weighted_gradebook|welcome|withdrawal_window|xapi)|learning_(analytics_report|portfolio|programs?)|company_(participants?|premium_settings|lms_activation)|class_feedback|my_course_workspaces|my_company_participant_invitations)(_|$)'
    or operation ~ '^(configure_|enrol_|import_|manage_|publish_|remove_|request_|reserve_|reuse_|send_|set_|share_|sign_|start_|submit_|withdraw_|cancel_own_|accept_|assign_|save_|mark_|read_|review_)(course_(assignment|attendance|chat|class|closeout|content|enrolment|evaluation|exam|h5p|lesson_log|lti|material|peer_feedback|quiz|scorm|session_attendance|submission|text_exam|welcome)|learning_program|company_(participant|lms_activation|premium|dispatch_class)|class_note)(_|$)'
    or operation = any(array['search_course_materials','reuse_course_material','course_workspace_navigation',
      'course_document_access','course_operation_destinations','published_course_exam_results',
      'reserve_participant_account_creation','reserve_class_participant_invitation','reserve_learning_portfolio_evidence',
      'prepare_lti_launch','prepare_lti_placement','consume_lti_launch','lti_begin_dynamic_registration','lti_deep_link_review',
      'inspect_retained_course_attendance','inspect_retained_course_files','retained_course_file_access',
      'inspect_company_course_chat','retained_company_lms','save_job_class_rating'])
  ) then
    raise insufficient_privilege using message = 'platform_lms_off';
  end if;
end;
$$;
revoke all on function private.require_portal_access_before_platform_lms(),
  private.require_portal_access() from public, anon, authenticated, service_role;
grant execute on function private.require_portal_access() to authenticated;

notify pgrst, 'reload schema';
commit;
