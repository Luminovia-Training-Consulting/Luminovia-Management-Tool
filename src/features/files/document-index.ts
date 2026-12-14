import { nativeRead } from "../../lib/native-read";
import type { PortalDocument } from "./schema";

type Lookup = {
  documents: { ids: string[] };
  page: {
    owner?: string;
    kind?: string;
    job?: string;
    before_at?: string;
    before_id?: string;
  };
  versions: { document: string; version?: string; before?: number };
  pdfs: { ids: string[] };
  job_pdf: { job: string; sha256: string };
  own_pdf: { owner: string; sha256: string; bytes: number };
  retry: { owner: string; client: string; scope: string };
};
type Pair = { id: string; document_id: string };
type Version = {
  id: string;
  version: number;
  status: string;
  created_at: string;
  original_name: string;
  sha256: string | null;
};
type Results = {
  documents: PortalDocument[];
  page: PortalDocument[];
  versions: Version[];
  pdfs: Pair[];
  job_pdf: Pair | null;
  own_pdf: string | null;
  retry: string | null;
};
export async function documentIndex<K extends keyof Lookup>(
  mode: K,
  args: Lookup[K],
  signal?: AbortSignal,
  token?: string,
): Promise<Results[K] | undefined> {
  return nativeRead<Results[K]>(
    "document_index",
    { p_lookup: mode, ...args },
    signal,
    token,
  );
}

export async function versionHistory(document: string, signal: AbortSignal) {
  const versions: Version[] = [];
  for (;;) {
    const before = versions.at(-1)?.version;
    const page = await documentIndex("versions", { document, before }, signal);
    if (!page) {
      if (!versions.length) return undefined;
      throw new Error("document_index_changed");
    }
    for (const row of page) {
      if (
        !Number.isSafeInteger(row.version) ||
        row.version >= (versions.at(-1)?.version ?? Infinity)
      )
        throw new Error("invalid_document_version_cursor");
      versions.push(row);
    }
    if (page.length < 250) return versions;
  }
}
