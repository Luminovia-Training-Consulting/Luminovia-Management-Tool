/** Bound a caller-authorized clean file read and preserve its Storage error contract. */
import { readMatchingFileBytes } from "../_shared/file-bytes.ts";
import { MAX_FILE_SIZE } from "./validation.ts";

type Version = {
  object_path: string;
  size_bytes: number;
  sha256: string | null;
};

type StorageResult = {
  data: ReadableStream<Uint8Array> | null;
  error: { status?: number | string; statusCode?: number | string } | null;
};

/** Match the selected version before the caller audits and reauthorizes the release. */
export async function standardDownloadBytes(
  version: Version,
  download: (path: string) => Promise<StorageResult>,
) {
  const { object_path, size_bytes, sha256 } = version;
  if (
    !Number.isSafeInteger(size_bytes) || size_bytes < 1 ||
    size_bytes > MAX_FILE_SIZE ||
    (sha256 !== null && !/^[a-f0-9]{64}$/.test(sha256))
  ) return { status: 409, error: "file_not_clean" } as const;
  try {
    const file = await download(object_path);
    if (file.error || !file.data) {
      const code = String(file.error?.statusCode ?? file.error?.status ?? "");
      if (code === "404" || code === "NoSuchKey") {
        return { status: 404, error: "file_not_found" } as const;
      }
      return { status: 503, error: "download_unavailable" } as const;
    }
    const bytes = await readMatchingFileBytes(file.data, size_bytes, sha256);
    return bytes
      ? { status: 200, bytes } as const
      : { status: 409, error: "file_not_clean" } as const;
  } catch {
    // Transport failures disclose neither the object path nor partial content.
    return { status: 503, error: "download_unavailable" } as const;
  }
}
