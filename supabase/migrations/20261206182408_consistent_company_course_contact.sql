begin;

-- Keep the implicit selection and the readiness check aligned with the
-- mailto/telephone controls. Explicit active records may still be displayed by
-- name while a missing or invalid channel keeps the contact check incomplete.
create function private.course_contact_reachable(p_name text, p_email text, p_phone text)
returns boolean language sql immutable set search_path = '' as $$
  select coalesce(btrim(p_name) <> '' and (
    (p_email ~ '^[^[:space:]@]+@[^[:space:]@]+[.][^[:space:]@]+$' and strpos(p_email, chr(92)) = 0)
    or (p_phone ~ '^[+0-9 ()./-]{3,50}$' and translate(p_phone, ' ()./-', '') ~ '^\+?[0-9]{3,20}$')
  ), false)
$$;

-- An explicitly saved company setting, including a clear, is authoritative.
-- Without a setting, only one reachable active contact can be inferred.
create function private.company_contact_selection(p_organisation_id uuid)
returns table(contact_id uuid, source text) language sql stable set search_path = '' as $$
  select candidate.id, case when candidate.configured then 'company_default' else 'company_single' end
  from (
    select contact.id, settings.organisation_id is not null as configured, count(*) over () as matches
    from public.organisations company
    join public.organisation_contacts contact on contact.organisation_id = company.id and contact.archived_at is null
    left join private.company_dispatch_settings settings on settings.organisation_id = company.id
    where company.id = p_organisation_id and company.archived_at is null
      and case when settings.organisation_id is not null then contact.id = settings.contact_id
        else private.course_contact_reachable(contact.name, contact.email, contact.phone) end
  ) candidate
  where candidate.matches = 1
$$;

-- Keep the existing atomic editor and distinguish a saved clear from a
-- missing or ambiguous selection in its directory response.
create or replace function private.company_class_directory(p_organisation_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare selection record;
begin
  if not private.company_dispatch_allowed(p_organisation_id) then raise insufficient_privilege; end if;
  select * into selection from private.company_contact_selection(p_organisation_id);
  return jsonb_build_object(
    'classes', private.dispatch_classes(p_organisation_id),
    'contact_id', selection.contact_id,
    'contact_source', coalesce(selection.source, case when exists (
      select 1 from private.company_dispatch_settings settings
      where settings.organisation_id = p_organisation_id and settings.contact_id is null
    ) then 'none' end),
    'contacts', (select coalesce(jsonb_agg(jsonb_build_object(
      'id', c.id, 'name', c.name, 'email', c.email, 'phone', c.phone) order by lower(c.name), c.id), '[]'::jsonb)
      from public.organisation_contacts c where c.organisation_id = p_organisation_id and c.archived_at is null)
  );
end;
$$;

-- Resolve the currently effective contact without copying a company default into
-- course settings. A prospective organisation change uses its own default; an
-- existing course-specific selection only applies within the current company.
create function private.course_contact_selection(p_run_id uuid, p_organisation_id uuid default null)
returns table(contact jsonb, source text) language sql stable set search_path = '' as $$
  select jsonb_build_object('name', effective.name, 'email', effective.email, 'phone', effective.phone),
    case when own_contact.id is not null then 'course' else inherited.source end
  from public.course_runs run
  join public.organisations company on company.id = coalesce(p_organisation_id, run.organisation_id)
    and company.archived_at is null
  left join private.course_workspace_settings settings on settings.run_id = run.id
  left join public.organisation_contacts own_contact on own_contact.id = settings.contact_id
    and own_contact.organisation_id = company.id and own_contact.archived_at is null
    and company.id = run.organisation_id
  left join lateral private.company_contact_selection(company.id) inherited on own_contact.id is null
  join public.organisation_contacts effective on effective.id = coalesce(own_contact.id, inherited.contact_id)
  where run.id = p_run_id and run.archived_at is null
$$;

revoke all on function private.course_contact_reachable(text,text,text),
  private.company_contact_selection(uuid), private.course_contact_selection(uuid,uuid)
from public, anon, authenticated, service_role;

-- Job details and Teaching Day keep their established access and contact
-- shapes. Their caller-specific checks run before this internal resolver.
create or replace function private.course_job_contact(p_run_id uuid, p_organisation_id uuid default null)
returns jsonb language sql stable set search_path = '' as $$
  select selection.contact from private.course_contact_selection(p_run_id, p_organisation_id) selection
$$;

-- Add the same live projection to Standard workspaces and its origin label to
-- internal workspaces. Reuse the Premium customer/assignment checks for the
-- inherited values. Learner-only reads retain their existing audience rules.
create or replace function private.course_workspace_with_meeting_link(p_run_id uuid)
returns jsonb language plpgsql stable security definer set search_path = ''
as $$
declare
  workspace jsonb := private.course_workspace(p_run_id);
  link private.course_meeting_links%rowtype;
  internal boolean := (select edition from private.installation_identity) = 'internal';
  can_read_customer boolean := private.can_read_course_customer(p_run_id);
begin
  if internal then
    if can_read_customer and (
      (workspace#>>'{access,manager}')::boolean or (workspace#>>'{access,client}')::boolean
      or exists (
        select 1 from public.jobs linked_job where linked_job.course_run_id = p_run_id
          and private.can_read_assignment_customer(linked_job.id)
      )
    ) then
      workspace := workspace || coalesce((
        select jsonb_build_object('contact', selection.contact, 'contact_source', selection.source)
        from private.course_contact_selection(p_run_id) selection
      ), '{"contact":null,"contact_source":null}'::jsonb);
    elsif workspace->'contact' <> 'null'::jsonb then
      workspace := workspace || '{"contact_source":"course"}'::jsonb;
    end if;
  end if;

  if (workspace->>'lms_enabled')::boolean is not true
    or workspace->>'delivery_type' <> 'online' or (workspace->>'ended')::boolean
    or not can_read_customer then
    return workspace || jsonb_build_object('meeting_link', null);
  end if;
  select * into link from private.course_meeting_links where course_run_id = p_run_id;
  return workspace
    || case when link.company_platform then jsonb_build_object('venue','') else '{}'::jsonb end
    || jsonb_build_object(
      'meeting_link', jsonb_build_object(
        'url', link.url, 'version', coalesce(link.version, 0),
        'can_edit', ((workspace#>>'{access,staff}')::boolean or (workspace#>>'{access,client}')::boolean)
          and (internal or coalesce(private.academy_course_access_status() = 'active', false))
      ) || case when link.company_platform then '{"company_platform":true}'::jsonb else '{}'::jsonb end
    );
end;
$$;

-- Preserve the existing readiness calculation and visibility boundaries while
-- using the real contact availability for its contact step.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.readiness_snapshot_for_start(uuid,boolean)'::regprocedure);
  previous constant text := $old$contact_ok := coalesce(length(trim(contact->>'name')) > 0 and
   (nullif(trim(contact->>'email'), '') is not null or nullif(trim(contact->>'phone'), '') is not null), false);$old$;
begin
  if cardinality(string_to_array(definition, previous)) <> 2 then
    raise exception 'Expected the current effective-contact readiness check';
  end if;
  execute replace(definition, previous,
    $new$contact_ok := private.course_contact_reachable(contact->>'name', contact->>'email', contact->>'phone');$new$);
end;
$migration$;

commit;
