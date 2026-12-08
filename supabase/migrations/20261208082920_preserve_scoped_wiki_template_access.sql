begin;

-- A wiki reference edited within an explicit company uses that company's live
-- editorial membership and template ownership. Global wiki references still
-- use catalogue visibility, including the stricter internal LMS tenant rule.
create or replace function private.wiki_template_in_scope(p_id uuid, p_organisation_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select private.actor_active() and exists (
    select 1 from public.course_templates template where template.id = p_id and
      case when p_organisation_id is not null then
        template.owner_organisation_id = p_organisation_id
        and private.client_has_organisation(p_organisation_id)
      else
        private.can_read_course_template(template.id) and (
          private.has_permission('courses.manage')
          or not private.has_role(array['client'])
          or (template.owner_organisation_id is null and (
            template.building_block_id is not null or not exists (
              select 1 from public.course_runs run
              where run.template_id = template.id and run.organisation_id is not null
            )
          ))
        )
      end
  );
$$;
revoke all on function private.wiki_template_in_scope(uuid,uuid) from public, anon, authenticated, service_role;

commit;
