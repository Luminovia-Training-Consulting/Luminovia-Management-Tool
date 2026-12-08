-- A delayed retry must never turn a completed verdict back into an active scan.
begin;

create function private.start_document_upload_scan(
  p_document_id uuid, p_version_id uuid, p_lease_id uuid
)
returns void language plpgsql security definer set search_path = '' as $$
declare
  uploader_id uuid;
  document_status text;
  version_status text;
begin
  if current_setting('role', true) is distinct from 'service_role' then
    raise insufficient_privilege;
  end if;
  select uploaded_by into uploader_id from public.document_versions
    where id = p_version_id and document_id = p_document_id;
  if not found then raise insufficient_privilege; end if;

  -- Follow the same lock order as ordinary completion and failure recording.
  perform 1 from public.profiles where id = uploader_id and active for share;
  if not found then raise insufficient_privilege; end if;
  perform 1 from private.deletion_upload_leases
    where id = p_lease_id and document_id = p_document_id
      and version_id = p_version_id for share;
  if not found then raise insufficient_privilege; end if;
  select status into document_status from public.documents
    where id = p_document_id and current_version_id = p_version_id
      and deleted_at is null for update;
  if not found or private.deletion_document_fenced(p_document_id) then
    raise exception 'Upload version is no longer current' using errcode = 'PT409';
  end if;
  if exists (select 1 from private.academy_course_material_intake where version_id = p_version_id)
    or exists (select 1 from private.course_submissions where version_id = p_version_id) then
    raise insufficient_privilege;
  end if;

  select status into version_status from public.document_versions
    where id = p_version_id and document_id = p_document_id
      and uploaded_by = uploader_id for update;
  if not found then raise insufficient_privilege; end if;
  if document_status not in ('quarantined', 'scanning', 'scan_error')
    or version_status not in ('quarantined', 'scanning', 'scan_error') then
    raise exception 'Upload scan state changed' using errcode = '55000';
  end if;
  update public.document_versions set status = 'scanning' where id = p_version_id;
  update public.documents set status = 'scanning' where id = p_document_id;
end;
$$;

create function public.start_document_upload_scan(
  p_document_id uuid, p_version_id uuid, p_lease_id uuid
)
returns void language sql security invoker set search_path = '' as $$
  select private.start_document_upload_scan(p_document_id, p_version_id, p_lease_id);
$$;

revoke all on function private.start_document_upload_scan(uuid,uuid,uuid),
  public.start_document_upload_scan(uuid,uuid,uuid) from public, anon, authenticated, service_role;
grant execute on function private.start_document_upload_scan(uuid,uuid,uuid),
  public.start_document_upload_scan(uuid,uuid,uuid) to service_role;

notify pgrst, 'reload schema';
commit;
