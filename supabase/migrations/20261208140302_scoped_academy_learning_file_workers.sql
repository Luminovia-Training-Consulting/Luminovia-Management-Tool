-- Keep raw document tables closed in Academy while enabling its existing LMS uploads.
begin;

create function private.learning_upload_scan(
  p_document_id uuid, p_version_id uuid, p_action text, p_lease_id uuid,
  p_sha256 text, p_scanner_version text
)
returns uuid language plpgsql security definer set search_path = '' as $$
declare
  uploader uuid;
  file_kind text;
  target_run uuid;
  expected_sha256 text;
  lease uuid;
  context jsonb;
  previous_claims text := current_setting('request.jwt.claims', true);
  previous_subject text := current_setting('request.jwt.claim.sub', true);
begin
  if current_setting('role', true) is distinct from 'service_role' then raise insufficient_privilege; end if;
  select version.uploaded_by, document.kind into uploader, file_kind
    from public.document_versions version join public.documents document on document.id = version.document_id
    where version.id = p_version_id and document.id = p_document_id and version.version = 1
      and document.kind in ('portfolio_evidence','scorm_package','h5p_package')
      and document.scope = 'personal' and document.owner_id = version.uploaded_by
      and document.uploaded_by = version.uploaded_by;
  if not found then raise insufficient_privilege; end if;

  -- A revoked uploader can no longer scan, but the worker can settle the exact lease.
  if p_action = 'end' then
    if p_lease_id is null or p_sha256 is not null or p_scanner_version is not null then
      raise invalid_parameter_value;
    end if;
    delete from private.deletion_upload_leases
      where id = p_lease_id and document_id = p_document_id and version_id = p_version_id returning id into lease;
    if not found then raise insufficient_privilege; end if;
    return lease;
  end if;
  if p_action is null or p_action not in ('begin','clean','rejected','scan_error') then
    raise invalid_parameter_value;
  end if;
  if p_action = 'begin' then
    perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('permanent-deletion', 0));
  end if;

  if file_kind = 'scorm_package' then
    select package.run_id into target_run from private.course_scorm_packages package where package.version_id = p_version_id;
  elsif file_kind = 'h5p_package' then
    select package.run_id into target_run from private.course_h5p_packages package where package.version_id = p_version_id;
  end if;
  -- The identity comes only from the owned reservation. Reuse its original
  -- authorization rather than granting the worker a course role of its own.
  perform set_config('request.jwt.claim.sub', uploader::text, true);
  perform set_config('request.jwt.claims', jsonb_build_object('sub',uploader,'role','authenticated','aal','aal1')::text, true);
  if file_kind = 'portfolio_evidence' then
    if (select edition from private.installation_identity) is distinct from 'internal' then
      perform private.lock_academy_course_access();
    end if;
    perform 1 from auth.users where id = uploader and email_confirmed_at is not null for share;
    if not found then raise insufficient_privilege; end if;
    perform 1 from public.profiles where id = uploader and active for share;
    if not found then raise insufficient_privilege; end if;
    perform 1 from public.user_roles where user_id = uploader order by role for share;
    if not private.learning_actor() then raise insufficient_privilege; end if;
    select upload.expected_sha256 into expected_sha256 from private.learning_portfolio_uploads upload
      where upload.version_id = p_version_id for share;
  else
    if target_run is null then raise insufficient_privilege; end if;
    context := private.lock_course_package_actor(target_run, file_kind = 'scorm_package');
    if (context->>'staff')::boolean is not true or private.course_submission_write_enabled() is not true then
      raise insufficient_privilege;
    end if;
    if file_kind = 'scorm_package' then
      select package.expected_sha256 into expected_sha256 from private.course_scorm_packages package
        where package.version_id = p_version_id and package.run_id = target_run and package.withdrawn_at is null for share;
    else
      select package.expected_sha256 into expected_sha256 from private.course_h5p_packages package
        where package.version_id = p_version_id and package.run_id = target_run and package.withdrawn_at is null for share;
    end if;
  end if;
  perform set_config('request.jwt.claim.sub', coalesce(previous_subject,''), true);
  perform set_config('request.jwt.claims', coalesce(previous_claims,''), true);
  if expected_sha256 is null or (p_action <> 'scan_error' and p_sha256 is distinct from expected_sha256) then
    raise insufficient_privilege;
  end if;

  if p_action = 'begin' then
    if p_lease_id is not null or p_scanner_version is not null then raise invalid_parameter_value; end if;
    lease := private.deletion_upload_begin(p_document_id, p_version_id);
    perform private.start_document_upload_scan(p_document_id, p_version_id, lease);
  elsif p_action = 'clean' then
    lease := p_lease_id;
    perform private.complete_document_upload(p_document_id, p_version_id, lease, p_sha256, p_scanner_version);
  else
    lease := p_lease_id;
    perform private.record_document_upload_scan_failure(p_document_id, p_version_id, lease, p_action, p_sha256, p_scanner_version);
  end if;
  return lease;
exception when others then
  perform set_config('request.jwt.claim.sub', coalesce(previous_subject,''), true);
  perform set_config('request.jwt.claims', coalesce(previous_claims,''), true);
  raise;
end;
$$;

create function public.learning_upload_scan(
  p_document_id uuid, p_version_id uuid, p_action text, p_lease_id uuid,
  p_sha256 text, p_scanner_version text
)
returns uuid language sql security invoker set search_path = '' as $$
  select private.learning_upload_scan(p_document_id,p_version_id,p_action,p_lease_id,p_sha256,p_scanner_version);
$$;

-- The Edge worker already checked the caller's exact grant, and repeats it
-- after reading the bytes. This lookup admits only the matching LMS registry.
create function private.learning_file_storage_path(
  p_kind text, p_version_id uuid, p_sha256 text, p_run_id uuid, p_round_number integer
)
returns text language sql stable security definer set search_path = '' as $$
  select version.object_path from public.document_versions version
  join public.documents document on document.current_version_id = version.id and document.id = version.document_id
  where current_setting('role', true) = 'service_role'
    and ((select edition from private.installation_identity) = 'internal'
      or private.academy_course_access_status() in ('active','grace'))
    and version.id = p_version_id and version.sha256 = p_sha256 and version.status = 'clean'
    and private.accepts_file_validation_receipt(version.scanner_version)
    and document.status = 'clean' and document.deleted_at is null and document.scope = 'personal'
    and not private.deletion_document_fenced(document.id)
    and case p_kind
      when 'portfolio_evidence' then document.kind = 'portfolio_evidence' and p_run_id is null and p_round_number is null
        and exists (select 1 from private.learning_portfolio_uploads upload
          where upload.version_id = version.id and upload.expected_sha256 = p_sha256)
      when 'peer_feedback' then document.kind = 'portfolio_evidence' and p_run_id is not null and p_round_number is not null
        and exists (select 1 from private.learning_portfolio_uploads upload
          where upload.version_id = version.id and upload.expected_sha256 = p_sha256)
        and exists (select 1 from private.lms_peer_entries entry
          where entry.run_id = p_run_id and entry.round_number = p_round_number
            and entry.attachment_version = version.id and entry.user_id = document.owner_id)
      when 'scorm_package' then document.kind = 'scorm_package' and p_round_number is null
        and exists (select 1 from private.course_scorm_packages package
          where package.version_id = version.id and package.run_id = p_run_id and package.expected_sha256 = p_sha256
            and package.published_at is not null and package.withdrawn_at is null)
      when 'h5p_package' then document.kind = 'h5p_package' and p_round_number is null
        and exists (select 1 from private.course_h5p_packages package
          where package.version_id = version.id and package.run_id = p_run_id and package.expected_sha256 = p_sha256
            and package.published_at is not null and package.withdrawn_at is null)
      else false
    end;
$$;

create function public.learning_file_storage_path(
  p_kind text, p_version_id uuid, p_sha256 text, p_run_id uuid, p_round_number integer
)
returns text language sql stable security invoker set search_path = '' as $$
  select private.learning_file_storage_path(p_kind,p_version_id,p_sha256,p_run_id,p_round_number);
$$;

revoke all on function private.learning_upload_scan(uuid,uuid,text,uuid,text,text),
  public.learning_upload_scan(uuid,uuid,text,uuid,text,text), private.learning_file_storage_path(text,uuid,text,uuid,integer),
  public.learning_file_storage_path(text,uuid,text,uuid,integer) from public, anon, authenticated, service_role;
grant execute on function private.learning_upload_scan(uuid,uuid,text,uuid,text,text),
  public.learning_upload_scan(uuid,uuid,text,uuid,text,text), private.learning_file_storage_path(text,uuid,text,uuid,integer),
  public.learning_file_storage_path(text,uuid,text,uuid,integer) to service_role;

do $migration$
declare
  gate text := pg_catalog.pg_get_functiondef('public.require_portal_access()'::regprocedure);
  reserve text := pg_catalog.pg_get_functiondef('private.reserve_document_before_contract_owner(text,text,bigint,text,text,uuid,uuid,uuid,uuid,uuid)'::regprocedure);
  gate_anchor constant text := '''/rpc/course_submission_storage_path''';
  quota_anchor constant text := '>limits.total_quota_bytes then raise exception ''Global upload quota reached''';
begin
  if cardinality(string_to_array(gate,gate_anchor)) <> 2
    or cardinality(string_to_array(reserve,quota_anchor)) <> 2 then
    raise exception 'Unexpected Academy worker gate or reservation quota';
  end if;
  execute replace(gate,gate_anchor,gate_anchor || ', ''/rpc/learning_upload_scan'', ''/rpc/learning_file_storage_path''');
  -- The existing global quota lock and exact retry precede this ceiling.
  execute replace(reserve,quota_anchor,$quota$>least(limits.total_quota_bytes, coalesce((
    select (licence.terms #>> '{limits,storage_bytes}')::bigint
      from private.installation_identity identity join private.installation_verified_licence licence using (installation_id)
      where identity.singleton and identity.edition <> 'internal'
  ), limits.total_quota_bytes)) then raise exception 'Global upload quota reached'$quota$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
