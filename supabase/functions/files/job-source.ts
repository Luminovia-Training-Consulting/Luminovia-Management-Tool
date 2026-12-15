/** Only the authorized job and its catalogue determine the private object path. */
import {sha256FileHex} from "../_shared/file-bytes.ts";
import {boundedBytes, RequestBodyTooLarge} from "../_shared/bounded-body.ts";
type Source = { sha256: string; file_name: string; max_bytes?: number };
const MAX_SOURCE_BYTES = 10 * 1024 * 1024;
type JobSourceDependencies = {
  select: () => Promise<Source | null>;
  exists: (path: string) => Promise<boolean>;
  download: (path: string) => Promise<Blob | ReadableStream<Uint8Array> | null>;
  recordDownload: () => Promise<boolean>;
};

function matchesSource(current: Source | null, source: Source) {
  return current?.sha256 === source.sha256 && current.file_name === source.file_name &&
    current.max_bytes === source.max_bytes;
}

/** Storage and the audit service do not grant access. Recheck the caller's
 * exact source selection after either operation before releasing a result. */
export async function readJobSource(availabilityOnly: boolean, deps: JobSourceDependencies) {
  const source = await deps.select();
  if (!source || !/^[a-f0-9]{64}$/.test(source.sha256))
    return { status: 403 } as const;
  const limit = source.max_bytes ?? MAX_SOURCE_BYTES;
  if (!Number.isSafeInteger(limit) || limit < 1 || limit > MAX_SOURCE_BYTES)
    return { status: 403 } as const;
  const path = `course-sources/${source.sha256}.pdf`;
  if (availabilityOnly) {
    const available = await deps.exists(path);
    if (!matchesSource(await deps.select(), source)) return { status: 403 } as const;
    return { status: available ? 204 : 404 } as const;
  }

  const file = await deps.download(path);
  if (!file) return { status: 404 } as const;
  let bytes: ArrayBuffer;
  try {
    const body = file instanceof Blob ? file.stream() : file;
    bytes = (await boundedBytes({body, headers: new Headers()}, limit)).buffer;
  } catch (error) {
    return { status: error instanceof RequestBodyTooLarge ? 409 : 503 } as const;
  }
  if (!bytes.byteLength) return { status: 409 } as const;
  const actual = await sha256FileHex(bytes);
  if (actual !== source.sha256) return { status: 409 } as const;

  if (!matchesSource(await deps.select(), source))
    return { status: 403 } as const;
  if (!await deps.recordDownload()) return { status: 503 } as const;
  if (!matchesSource(await deps.select(), source))
    return { status: 403 } as const;
  return { status: 200, bytes, name: source.file_name } as const;
}
