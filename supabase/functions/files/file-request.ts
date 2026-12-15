import { storageOnly, workerRequest } from "../_shared/native.ts";

export const academyMaterialMaxBytes = 10 * 1024 * 1024;

export type FileRequest = {
  scopedIntake: boolean;
  learningReadAction: string | null;
  archiveFormat: "h5p" | "scorm" | null;
  maxBytes: number;
};

const learningActions = new Set([
  "course_scorm_download",
  "course_h5p_download",
  "course_peer_feedback_download",
]);

function valid(value: unknown): value is FileRequest | null {
  if (value === null) return true;
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const item = value as Record<string, unknown>;
  return typeof item.scopedIntake === "boolean" &&
    (item.learningReadAction === null ||
      (typeof item.learningReadAction === "string" &&
        learningActions.has(item.learningReadAction))) &&
    (item.archiveFormat === null || item.archiveFormat === "h5p" ||
      item.archiveFormat === "scorm") &&
    item.maxBytes ===
      (item.scopedIntake ? academyMaterialMaxBytes : 100 * 1024 * 1024);
}

export async function fileRequest(
  url: URL,
  multipart: boolean,
  download?: unknown,
): Promise<FileRequest | null | "unavailable"> {
  if (!storageOnly) {
    const legacy = await import("./academy-material.ts");
    return legacy.legacyFileRequest(url, multipart);
  }
  // No supported mode contains identifiers or extra query fields.
  if (url.search.length > 128) return null;
  const result = await workerRequest<FileRequest | null>(
    "files",
    "file_request",
    JSON.stringify({ query: url.search, multipart, ...(multipart ? {} : { download }) }),
  );
  if (result.error || !valid(result.data)) return "unavailable";
  return result.data;
}
