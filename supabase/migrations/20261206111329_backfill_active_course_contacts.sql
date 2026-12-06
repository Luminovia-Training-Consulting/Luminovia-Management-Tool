begin;

-- Use the same callable email and telephone formats as the course contact links.
-- An explicit company default (including a clear) takes precedence. Without a
-- saved default, require exactly one reachable contact for that company.
with eligible_company_contacts as (
  select contact.organisation_id, (array_agg(contact.id))[1] as contact_id
  from public.organisation_contacts contact
  left join private.company_dispatch_settings dispatch
    on dispatch.organisation_id = contact.organisation_id
  where contact.archived_at is null
    and btrim(contact.name) <> ''
    and (
      (contact.email ~ '^[^[:space:]@]+@[^[:space:]@]+\.[^[:space:]@]+$'
        and strpos(contact.email, chr(92)) = 0)
      or (
        contact.phone ~ '^[+0-9 ()./-]{3,50}$'
        and translate(contact.phone, ' ()./-', '') ~ '^\+?[0-9]{3,20}$'
      )
    )
    and (dispatch.organisation_id is null or dispatch.contact_id = contact.id)
  group by contact.organisation_id
  having count(*) = 1
)
insert into private.course_workspace_settings as settings (run_id, contact_id, version)
select run.id, eligible.contact_id, 1
from public.course_runs run
join public.organisations company on company.id = run.organisation_id
  and company.archived_at is null
join eligible_company_contacts eligible on eligible.organisation_id = company.id
left join private.course_workspace_settings current_settings on current_settings.run_id = run.id
where run.archived_at is null
  and current_settings.contact_id is null
  and coalesce(current_settings.version, 0) = 0
  and exists (
    select 1 from public.course_sessions session
    where session.course_run_id = run.id and session.ends_at > statement_timestamp()
  )
on conflict (run_id) do update
set contact_id = excluded.contact_id, version = settings.version + 1
-- Keep explicit choices, including an earlier clear, and concurrent edits.
where settings.contact_id is null and settings.version = 0;

commit;
