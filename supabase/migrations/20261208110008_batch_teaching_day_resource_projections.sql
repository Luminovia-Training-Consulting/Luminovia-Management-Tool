begin;

-- Keep the signed-in lecturer's existing day and assignment boundary. Resources
-- and file counts are computed once for each course or job in the bounded day.
create or replace function private.teaching_day()
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  zone text;
  day date;
  begins timestamptz;
  ends timestamptz;
  result jsonb;
begin
  if not private.actor_active() then
    raise exception 'Active account required' using errcode = '42501';
  end if;
  select profile.time_zone into zone from public.profiles profile where profile.id = auth.uid();
  day := (now() at time zone zone)::date;
  begins := day::timestamp at time zone zone;
  ends := (day + 1)::timestamp at time zone zone;

  with own_slots as materialized (
    select session.id, session.starts_at, session.ends_at, claim.id as claim_id,
      job.id as job_id, job.title, job.customer_name, job.time_zone, job.delivery_type, job.location,
      run.id as course_run_id
    from public.assignment_sessions session
    join public.job_claims claim on claim.id = session.claim_id
    join public.jobs job on job.id = claim.job_id
    left join public.course_runs run on run.id = job.course_run_id and run.archived_at is null
    where private.lecturer_actor() and claim.lecturer_id = auth.uid() and session.lecturer_id = auth.uid()
      and claim.status = 'confirmed' and session.released_at is null
      and session.starts_at < ends and session.ends_at > begins and private.can_read_job(job.id)
    order by session.starts_at, session.id
    limit 100
  ), course_materials as materialized (
    select course.course_run_id, material.items, material.total,
      (select jsonb_build_object('done', count(*) filter (where item.done), 'total', count(*))
       from private.course_preparation_items item where item.run_id = course.course_run_id) as preparation
    from (select distinct course_run_id from own_slots where course_run_id is not null) course
    cross join lateral (
      -- Read exact linked versions. Apply the current course audience policy
      -- once before computing both the preview and the complete authorised count.
      with authorised as materialized (
        select link.id, link.version_id, version.original_name, version.sha256, link.category, link.created_at
        from private.course_resources link
        join public.document_versions version on version.id = link.version_id
        join public.documents document on document.id = version.document_id
        where link.run_id = course.course_run_id and link.removed_at is null
          and version.status = 'clean' and version.sha256 ~ '^[0-9a-f]{64}$'
          and document.deleted_at is null and document.kind = 'material'
          and private.course_resource_allowed(link.id)
      )
      select (select count(*) from authorised) as total,
        coalesce((select jsonb_agg(jsonb_build_object('id', resource.id, 'version_id', resource.version_id,
          'name', resource.original_name, 'sha256', resource.sha256, 'category', resource.category)
          order by resource.created_at, resource.id)
          from (select * from authorised order by created_at, id limit 10) resource), '[]'::jsonb) as items
    ) material
  ), job_documents as materialized (
    select job.job_id, material.items, material.total
    from (select distinct job_id from own_slots) job
    cross join lateral (
      with authorised as materialized (
        select document.id, document.original_name, document.created_at
        from public.documents document
        where document.job_id = job.job_id and document.kind = 'material'
          and document.status = 'clean' and document.deleted_at is null
          and private.can_access_document(document.id)
      )
      select (select count(*) from authorised) as total,
        coalesce((select jsonb_agg(jsonb_build_object('id', document.id, 'name', document.original_name)
          order by document.created_at, document.id)
          from (select * from authorised order by created_at, id limit 20) document), '[]'::jsonb) as items
    ) material
  )
  select coalesce(jsonb_agg(jsonb_build_object(
    'id', slot.id, 'claim_id', slot.claim_id, 'job_id', slot.job_id, 'title', slot.title,
    'customer_name', private.visible_job_customer(slot.job_id, slot.customer_name),
    'starts_at', slot.starts_at, 'ends_at', slot.ends_at, 'time_zone', slot.time_zone,
    'delivery_type', slot.delivery_type, 'location', private.visible_job_location(slot.job_id, slot.location),
    'course_run_id', slot.course_run_id,
    'course_contact', case when private.can_read_assignment_customer(slot.job_id)
      then private.course_job_contact(slot.course_run_id) end,
    'shared_preparation', course.preparation,
    'course_resources', coalesce(course.items, '[]'::jsonb), 'course_resource_count', coalesce(course.total, 0),
    'documents', files.items, 'document_count', files.total,
    'preparation', jsonb_build_object(
      'materials_ready', coalesce(preparation.materials_ready, false),
      'location_ready', coalesce(preparation.location_ready, false),
      'contact_ready', coalesce(preparation.contact_ready, false),
      'version', coalesce(preparation.version, 0))
  ) order by slot.starts_at, slot.id), '[]'::jsonb)
  into result
  from own_slots slot
  left join course_materials course on course.course_run_id = slot.course_run_id
  join job_documents files on files.job_id = slot.job_id
  left join private.teaching_preparation preparation on preparation.claim_id = slot.claim_id;

  return jsonb_build_object('day', day, 'time_zone', zone, 'sessions', result);
end;
$$;

commit;
