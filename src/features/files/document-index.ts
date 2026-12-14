import { db } from "../../lib/supabase";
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

async function versions(
  document: string,
  signal: AbortSignal,
  version?: string,
  before?: number,
): Promise<Version[]> {
  const page = await documentIndex(
    "versions",
    { document, version, before },
    signal,
  );
  if (!import.meta.env.PORTAL_STORAGE_ONLY && page === undefined) {
    const query = db()
      .from("document_versions")
      .select("id,version,status,created_at,original_name,sha256")
      .eq("document_id", document)
      .order("version", { ascending: false })
      .limit(version ? 1 : 250);
    if (version) query.eq("id", version);
    if (before !== undefined) query.lt("version", before);
    const { data, error } = await query.abortSignal(signal);
    if (error) throw error;
    return (data ?? []) as Version[];
  }
  if (!Array.isArray(page) || page.length > (version ? 1 : 250))
    throw new Error("invalid_document_version_page");
  return page;
}

export async function documentVersion(
  document: string,
  version: string,
  signal: AbortSignal,
) {
  const [row] = await versions(document, signal, version);
  if (row && row.id !== version) throw new Error("invalid_document_version");
  return row ?? null;
}

export async function versionHistory(document: string, signal: AbortSignal) {
  const history: Version[] = [];
  for (;;) {
    const page = await versions(
      document,
      signal,
      undefined,
      history.at(-1)?.version,
    );
    for (const row of page) {
      if (
        !Number.isSafeInteger(row.version) ||
        row.version < 1 ||
        row.version >= (history.at(-1)?.version ?? Infinity)
      )
        throw new Error("invalid_document_version_cursor");
      history.push(row);
    }
    if (page.length < 250) return history;
  }
}
