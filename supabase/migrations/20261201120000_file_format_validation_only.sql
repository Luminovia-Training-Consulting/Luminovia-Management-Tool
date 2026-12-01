-- File uploads rely on bounded format/content validation only. Preserve old
-- per-version receipts so existing private files remain readable.
begin;

create or replace function private.is_academy_format_receipt(p_receipt text)
returns boolean language sql stable set search_path = '' as $$
  select p_receipt = 'Academy file validation v1 (no malware scan)'
    and coalesce((select edition in ('customer-managed', 'customer-self-hosted')
      from private.installation_identity where singleton), false);
$$;

create or replace function private.accepts_file_validation_receipt(p_receipt text)
returns boolean language sql stable set search_path = '' as $$
  select p_receipt like 'ClamAV %'
    or p_receipt = 'Luminovia file format validation v1'
    or private.is_academy_format_receipt(p_receipt);
$$;

revoke all on function private.is_academy_format_receipt(text),
  private.accepts_file_validation_receipt(text)
  from public, anon, authenticated, service_role;

-- Company contract readiness is consumed by lecturer allocation. Keep its
-- exact-version, retained-file and digest checks while accepting current
-- format-validation receipts alongside historical scanner receipts.
create or replace view private.ready_organisation_contracts as
  select f.organisation_id, d.id, v.id as version_id, d.original_name, d.created_at, v.sha256,
    f.shared_with_company
  from private.organisation_contract_files f
  join public.documents d on d.id = f.document_id and d.current_version_id = f.version_id
  join public.document_versions v on v.id = f.version_id and v.document_id = d.id
  where f.retained_at is not null and d.kind = 'organisation_contract'
    and d.deleted_at is null and d.status = 'clean' and v.status = 'clean'
    and v.mime_type = 'application/pdf' and v.version = 1
    and v.sha256 = f.expected_sha256
    and private.accepts_file_validation_receipt(v.scanner_version);

commit;
