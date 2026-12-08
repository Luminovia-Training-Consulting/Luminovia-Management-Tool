begin;

-- Prepare the same ordered material page without running its authorization
-- routine over unrelated material. The existing public wrapper and grants stay in force.
create or replace function private.search_course_materials(p_course_id uuid, p_search text, p_category text, p_offset integer)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  manager boolean := private.has_permission('courses.manage');
  dedicated boolean := (select edition from private.installation_identity) is distinct from 'internal';
  licence text;
  needle text := lower(trim(coalesce(p_search, '')));
begin
  if not (private.actor_active() or private.participant_actor()) then
    raise exception 'Active course account required' using errcode = '42501';
  end if;
  if length(needle) > 200 or p_offset is null or p_offset < 0
      or (p_category is not null and p_category not in ('material', 'report', 'archived', 'master')) then
    raise exception 'Invalid material filters' using errcode = '22023';
  end if;
  if dedicated then
    licence := private.academy_course_access_status();
    if licence is null or licence not in ('active', 'grace') then return '[]'::jsonb; end if;
  end if;

  return (
    -- Each live access branch has a matching organisation membership, teaching
    -- claim or enrolment. These inexpensive candidates can still fail the exact
    -- package, account, audience or current sharing checks applied below.
    with scoped_ids as (
      select run.id from public.client_organisation_memberships membership
      join public.course_runs run on run.organisation_id=membership.organisation_id
      where not manager and membership.user_id=actor and membership.removed_at is null
        and run.archived_at is null and run.organisation_id is not null
      union
      select job.course_run_id from public.job_claims claim join public.jobs job on job.id=claim.job_id
      where not manager and claim.lecturer_id=actor and claim.status='confirmed' and job.course_run_id is not null
      union
      select enrolment.course_run_id from public.course_enrolments enrolment
      where not manager and enrolment.user_id=actor and enrolment.status in ('enrolled','completed')
    ), candidates as (
      select run.id from public.course_runs run where manager and run.archived_at is null
      union all select id from scoped_ids
    ), scoped_resources as materialized (
      select resource.* from candidates
      join private.course_resources resource on resource.run_id=candidates.id
      where resource.removed_at is null and (p_course_id is null or resource.run_id=p_course_id)
    )
    select coalesce(jsonb_agg(to_jsonb(page) order by page.name collate "C", page.id), '[]'::jsonb)
    from (
      select ordered.id, (ordered.run).id as course_id, ordered.course_title,
        case when private.can_read_course_customer((ordered.run).id) then ordered.organisation_name end as organisation_name, ordered.name,
        (ordered.file_version).version as version, (ordered.material).category as category, (ordered.material).audience as audience, ordered.metadata_content as metadata,
        coalesce(ordered.metadata_revision, 0) as metadata_revision,
        case when ordered.metadata_revision is not null and (
          private.has_permission('courses.manage') or
          (private.lecturer_actor() and private.course_has_current_teacher((ordered.run).id))
        ) then (private.course_workspace_context_for_package((ordered.run).id,true)->>'staff')::boolean is true
          else false end as can_read_metadata_history,
        case when (not dedicated or licence = 'active') and (
          private.has_permission('courses.manage') or
          (private.lecturer_actor() and (ordered.material).created_by = auth.uid() and private.course_has_current_teacher((ordered.run).id))
        ) then private.can_edit_course_material_metadata(
          ordered.material, ordered.document, ordered.file_version, private.course_workspace_context_for_package((ordered.run).id,true), dedicated
        ) else false end as can_edit_metadata,
        (not dedicated or licence = 'active') and (
          private.has_permission('courses.manage') or
          private.lms_client_has_organisation((ordered.run).organisation_id) or
          (private.lecturer_actor() and private.course_has_current_teacher((ordered.run).id))
        ) as can_upload,
        (not dedicated or licence = 'active') and (ordered.material).category = 'material'
          and (ordered.material).created_by = auth.uid() and (ordered.document).scope = 'personal'
          and (ordered.document).owner_id = auth.uid() and (ordered.document).uploaded_by = auth.uid()
          and (ordered.file_version).uploaded_by = auth.uid() and (ordered.document).kind = 'material'
          and coalesce((ordered.file_version).sha256 ~ '^[0-9a-f]{64}$', false)
          and (not dedicated or nullif(btrim((ordered.file_version).scanner_version), '') is not null)
          and not private.deletion_document_fenced((ordered.document).id)
          and not private.course_document_is_dedicated((ordered.document).id)
          and (private.has_permission('courses.manage') or
            (private.lecturer_actor() and private.course_has_current_teacher((ordered.run).id)))
          as can_reuse
      from (
        select resource.id, file_version.original_name as name,
          resource::private.course_resources as material, run, template.title as course_title,
          organisation.name as organisation_name, file_version, document, metadata.content as metadata_content,
          metadata.revision as metadata_revision
        from scoped_resources resource
        join public.course_runs run on run.id = resource.run_id
        join public.course_templates template on template.id = run.template_id
        left join public.organisations organisation on organisation.id = run.organisation_id
        join public.document_versions file_version on file_version.id = resource.version_id
        join public.documents document on document.id = file_version.document_id
        left join lateral (
          select revision, content from private.course_material_metadata_revisions
          where resource_id = resource.id order by revision desc limit 1
        ) metadata on true
        where run.archived_at is null and resource.removed_at is null
          and document.deleted_at is null and file_version.status = 'clean'
          and (not dedicated or coalesce(file_version.sha256 ~ '^[0-9a-f]{64}$', false))
          and (p_course_id is null or run.id = p_course_id)
          and case when p_category = 'archived' then metadata.content->'library_archived' = 'true'::jsonb
            when p_category = 'master' then metadata.content->'library_master' = 'true'::jsonb
              and metadata.content->'library_archived' is distinct from 'true'::jsonb
            else metadata.content->'library_archived' is distinct from 'true'::jsonb
              and (p_category is null or resource.category = p_category)
          end
          and (needle = '' or strpos(lower(file_version.original_name), needle) > 0
            or strpos(lower(metadata.content->>'title'), needle) > 0
            or strpos(lower(metadata.content->>'description'), needle) > 0
            or strpos(lower(metadata.content->>'subject'), needle) > 0
            or strpos(lower(metadata.content->>'learning_objectives'), needle) > 0
            or exists (select 1 from jsonb_array_elements(case when jsonb_typeof(metadata.content->'competencies')='array' then metadata.content->'competencies' else '[]'::jsonb end) as competency(value)
              where strpos(lower(competency.value->>'code'), needle) > 0
                or strpos(lower(competency.value->>'title'), needle) > 0)
            or exists (select 1 from jsonb_array_elements_text(case when jsonb_typeof(metadata.content->'tags')='array' then metadata.content->'tags' else '[]'::jsonb end) as tag(value)
              where strpos(lower(tag.value), needle) > 0))
        -- Keep the ordered candidates behind an OFFSET barrier. PostgreSQL
        -- can then stop checking access after the requested visible page.
        order by file_version.original_name collate "C", resource.id
        offset 0
      ) ordered
      -- The same per-resource decision still governs every visible result.
      where case when private.course_resource_allowed(ordered.id) then
        case when p_category in ('archived', 'master') then
          (private.course_workspace_context_for_package((ordered.run).id,true)->>'staff')::boolean is true
        else true end
      else false end
      order by ordered.name collate "C", ordered.id
      limit 25 offset p_offset
    ) page
  );
end;
$$;

commit;
