import { db } from "../../lib/supabase";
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
  signal?.throwIfAborted();
  const request = db().rpc("document_index", { p_lookup: mode, ...args });
  if (token) request.setHeader("Authorization", `Bearer ${token}`);
  if (signal) request.abortSignal(signal);
  const { data, error } = await request;
  signal?.throwIfAborted();
  // Only an older PostgREST schema that explicitly lacks this route may
  // use the legacy read. Null is an authoritative miss on the Rust path.
  if (error?.code === "PGRST202" && error.message.includes("document_index"))
    return undefined;
  if (error) throw error;
  return data as Results[K];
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
