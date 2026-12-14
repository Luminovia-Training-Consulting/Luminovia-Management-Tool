import { nativeUser } from "../_shared/native.ts";
import type { evidenceReader } from "../_shared/file-evidence.ts";
import { organisationContractBytes } from "./organisation-contract-download.ts";
import { MAX_FILE_SIZE } from "./validation.ts";
import type { SupabaseClient } from "npm:@supabase/supabase-js@2.119.0";

// Compatibility for installations without a native file worker. No module-level
// client or grant cache. Each read is scoped by the caller's selection callback.
export function legacyEvidence(service: SupabaseClient, actor: string) {
  return {
    async version(id: string) {
      const result = await service.from("document_versions")
        .select(
          "id,document_id,object_path,status,mime_type,original_name,size_bytes,sha256",
        )
        .eq("id", id).maybeSingle();
      return result.error ? null : result.data;
    },
    async document(id: string) {
      const result = await service.from("documents")
        .select("owner_id,scope,kind,deleted_at").eq("id", id).maybeSingle();
      return result.error ? null : result.data;
    },
    async audit(
      action:
        | "qualification.evidence_downloaded"
        | "contract.review_downloaded"
        | "organisation.contract_downloaded"
        | "expense.receipt_downloaded",
      resource: string,
      version?: string,
    ) {
      const result = await service.from("audit_events").insert({
        actor_id: actor,
        action,
        resource_id: resource,
        ...(version ? { details: { version_id: version } } : {}),
      });
      return !result.error;
    },
    async jobSourceAudit(job: string, source: string) {
      const result = await service.from("audit_events").insert({
        actor_id: actor,
        action: "job.source_downloaded",
        resource_id: job,
        details: { source_id: source },
      });
      return !result.error;
    },
    async documentDownloadAudit(document: string) {
      const result = await service.from("audit_events").insert({
        actor_id: actor,
        action: "document.downloaded",
        resource_id: document,
      });
      return !result.error;
    },
  };
}

export function legacyProfileActive(user: SupabaseClient, actor: string) {
  return user.from("profiles").select("id,active").eq("id", actor)
    .maybeSingle();
}

export function legacyVisibleDocument(user: SupabaseClient, id: string) {
  return user.from("documents").select(
    "id,owner_id,scope,kind,room_id,job_id,original_name,mime_type,size_bytes,status,current_version_id,deleted_at",
  ).eq("id", id).maybeSingle();
}

export function legacyVersionMetadata(
  user: SupabaseClient,
  document: string,
  version: string,
) {
  return user.from("document_versions").select(
    "id,object_path,status,original_name,mime_type,size_bytes,sha256",
  ).eq("id", version).eq("document_id", document).maybeSingle();
}

/** Preserve the old job-source grant checks around the exact metadata projection. */
export async function legacyJobSource(
  user: SupabaseClient,
  actor: string,
  job: string,
  source: string,
  buildingBlock: string,
  managesJobs: boolean,
) {
  if (!managesJobs) {
    const assignment = await user.from("job_claims").select("id")
      .eq("job_id", job).eq("lecturer_id", actor).eq("status", "confirmed")
      .limit(1).maybeSingle();
    if (assignment.error || !assignment.data) return null;
  }
  const result = await user.from("building_block_sources")
    .select("sha256,file_name").eq("id", source)
    .eq("building_block_id", buildingBlock).maybeSingle();
  return result.error ? null : result.data;
}

// Mixed installations may have either native caller access or native file reads.
export async function reviewContract(
  user: SupabaseClient,
  service: SupabaseClient,
  actor: string,
  token: string,
  owner: string,
  versionId: string,
  evidence: ReturnType<typeof evidenceReader>,
  readCleanObjectStream: (
    path: string,
  ) => Promise<ReadableStream<Uint8Array> | null>,
) {
  const legacy = legacyEvidence(service, actor);
  const reader = evidence ?? legacy;
  const selection = async () => {
    type Candidate = { version_id: string; file_name: string };
    const name = "contract_registration_candidates";
    const args = { p_user_id: owner };
    const candidates = await nativeUser<Candidate[]>(
      token,
      name,
      args,
      async () => {
        const result = await user.rpc(name, args)
          .eq("version_id", versionId).maybeSingle<Candidate>();
        return {
          data: result.data ? [result.data] : null,
          error: result.error,
        };
      },
    );
    const matching = Array.isArray(candidates.data)
      ? candidates.data.filter((candidate) =>
        candidate.version_id === versionId
      )
      : [];
    if (candidates.error || matching.length !== 1) return null;
    const row = await reader.version(
      versionId,
    );
    return !row ? null : {
      document_id: row.document_id,
      version_id: versionId,
      sha256: row.sha256,
      file_name: matching[0].file_name,
    };
  };
  const grant = await selection();
  if (!grant) throw new Error("access_denied");
  return organisationContractBytes(
    grant.document_id,
    MAX_FILE_SIZE,
    {
      selection,
      version: async (id) => reader.version(id),
      download: readCleanObjectStream,
      recordDownload: async () =>
        evidence ? evidence.recordDownload() : legacy.audit(
          "contract.review_downloaded",
          versionId,
        ),
    },
  );
}
