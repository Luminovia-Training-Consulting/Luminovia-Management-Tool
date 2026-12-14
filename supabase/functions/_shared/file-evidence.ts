import { nativeEnabled, workerRequest } from "./native.ts";

type EvidenceKind =
  | "avatar"
  | "certificate"
  | "contract"
  | "organisation_contract"
  | "expense";
interface Evidence {
  id: string;
  document_id: string;
  object_path: string;
  status: string;
  original_name: string;
  mime_type: string;
  size_bytes: number;
  sha256: string;
  grant_verified?: boolean;
  document: {
    owner_id: string;
    scope: string;
    kind: string;
    deleted_at: string | null;
  };
}

export async function courseFilePath(version: string, digest: string) {
  const result = await workerRequest<{ object_path: string }>(
    "files",
    "file_evidence_metadata",
    JSON.stringify({
      p_kind: "course",
      p_version_id: version,
      p_sha256: digest,
    }),
  );
  return result.error ? null : result.data?.object_path ?? null;
}

// Bound to a single HTTP request. Fetch the document and exact version in
// one snapshot. Grant checks and the post-download receipt stay independent.
export function evidenceReader(
  kind: EvidenceKind,
  target: string,
  actor: string,
  sha?: string,
) {
  if (!nativeEnabled("PORTAL_RUST_FILES_WORKER")) return null;
  let pending: Promise<Evidence | null> | undefined;
  let selected: string | undefined;
  const args = (version: string) => ({
    p_kind: kind,
    p_target_id: target,
    p_version_id: version,
    p_sha256: sha,
  });
  const version = (id: string, grant?: Record<string, unknown>) => {
    selected = id;
    pending = workerRequest<Evidence>(
      "files",
      "file_evidence_metadata",
      JSON.stringify({ ...args(id), p_grant: grant }),
    )
      .then((result) => result.error ? null : result.data);
    return pending;
  };
  return {
    version,
    async grantedVersion(id: string, grant: Record<string, unknown>) {
      const row = await version(id, grant);
      return row?.grant_verified === true ? row : null;
    },
    async document(id: string) {
      const row = await pending;
      return row?.document_id === id ? row.document : null;
    },
    async recordDownload() {
      if (!selected || !await pending) return false;
      const receipt = await workerRequest<boolean>(
        "files",
        "record_evidence_download",
        JSON.stringify({ ...args(selected), p_actor_id: actor }),
      );
      return !receipt.error && receipt.data === true;
    },
  };
}
