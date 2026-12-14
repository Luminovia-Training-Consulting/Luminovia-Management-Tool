/** Release only the exact Rust-authorized evidence version and audit its download. */
import { finishAuditedDownload } from "./download-release.ts";
import { verifiedDownloadBytes } from "./organisation-contract-download.ts";
import type { evidenceReader } from "../_shared/file-evidence.ts";

export async function nativeEvidenceBytes(
  kind: "certificate" | "contract" | "organisation_contract",
  reader: NonNullable<ReturnType<typeof evidenceReader>>,
  selection: () => Promise<Record<string, unknown> | null>,
  download: (path: string) => Promise<ReadableStream<Uint8Array> | null>,
): Promise<
  { bytes: Uint8Array; name: string; mime_type: string; original_name: string }
> {
  const selected = await selection();
  if (!selected || typeof selected.version_id !== "string") {
    throw new Error("access_denied");
  }
  const version = await reader.grantedVersion(selected.version_id, selected);
  if (
    !version || version.id !== selected.version_id ||
    version.status !== "clean" ||
    typeof version.object_path !== "string" ||
    typeof version.sha256 !== "string" ||
    !/^[a-f0-9]{64}$/.test(version.sha256) ||
    !Number.isSafeInteger(version.size_bytes) ||
    version.size_bytes < 1 || typeof version.mime_type !== "string" ||
    typeof version.original_name !== "string"
  ) throw new Error("access_denied");
  const keys = kind === "certificate"
    ? ["id", "user_id", "document_id", "version_id", "sha256", "name"]
    : kind === "contract"
    ? ["user_id", "document_id", "version_id", "sha256", "file_name"]
    : ["document_id", "version_id", "sha256", "file_name"];
  const bytes = await verifiedDownloadBytes(
    await download(version.object_path),
    version.size_bytes,
    version.sha256,
  );
  await finishAuditedDownload(async () => {
    const current = await selection();
    return current !== null &&
      keys.every((key) => selected[key] === current[key]);
  }, reader.recordDownload);
  return {
    bytes,
    name: version.original_name,
    mime_type: version.mime_type,
    original_name: version.original_name,
  };
}
