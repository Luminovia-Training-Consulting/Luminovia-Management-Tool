/** Only the authorized job and its catalogue determine the private object path. */
import {sha256FileHex} from "../_shared/file-bytes.ts";
type Source = { sha256: string; file_name: string };
type JobSourceDependencies = {
  select: () => Promise<Source | null>;
  exists: (path: string) => Promise<boolean>;
  download: (path: string) => Promise<Blob | null>;
  recordDownload: () => Promise<boolean>;
};

function matchesSource(current: Source | null, source: Source) {
  return current?.sha256 === source.sha256 && current.file_name === source.file_name;
}

/** Storage and the audit service do not grant access. Recheck the caller's
 * exact source selection after either operation before releasing a result. */
export async function readJobSource(availabilityOnly: boolean, deps: JobSourceDependencies) {
  const source = await deps.select();
  if (!source || !/^[a-f0-9]{64}$/.test(source.sha256))
    return { status: 403 } as const;
  const path = `course-sources/${source.sha256}.pdf`;
  if (availabilityOnly) {
    const available = await deps.exists(path);
    if (!matchesSource(await deps.select(), source)) return { status: 403 } as const;
    return { status: available ? 204 : 404 } as const;
  }

  const file = await deps.download(path);
  if (!file) return { status: 404 } as const;
  if (!file.size || file.size > 10 * 1024 * 1024)
    return { status: 409 } as const;
  const bytes = await file.arrayBuffer();
  const actual = await sha256FileHex(bytes);
  if (actual !== source.sha256) return { status: 409 } as const;

  if (!matchesSource(await deps.select(), source))
    return { status: 403 } as const;
  if (!await deps.recordDownload()) return { status: 503 } as const;
  if (!matchesSource(await deps.select(), source))
    return { status: 403 } as const;
  return { status: 200, bytes, name: source.file_name } as const;
}
