import { nativeRead } from "./native-read";
import type { Expertise, Profile, Topic } from "./types";

export function directoryProfile(
  user: string,
  details: true,
  signal: AbortSignal,
): Promise<Profile | null | undefined>;
export function directoryProfile(
  user: string,
  details: boolean,
  signal: AbortSignal,
): Promise<Pick<Profile, "id" | "display_name" | "active"> | null | undefined>;
export function directoryProfile(
  user: string,
  details: boolean,
  signal: AbortSignal,
) {
  return nativeRead<Profile | null>(
    "session_directory",
    { p_lookup: "profile", user, details },
    signal,
  );
}

async function paged<T>(
  args: Record<string, unknown>,
  key: (row: T) => string,
  signal: AbortSignal,
) {
  const rows: T[] = [];
  let after: string | undefined;
  for (;;) {
    const page = await nativeRead<T[]>(
      "session_directory",
      { ...args, after },
      signal,
    );
    if (page === undefined && !after) return undefined;
    if (!Array.isArray(page) || page.length > 500)
      throw new Error("invalid_directory_page");
    for (const row of page) {
      const id = key(row);
      if (!id || (after && after >= id))
        throw new Error("invalid_directory_cursor");
      rows.push(row);
      after = id;
    }
    if (page.length < 500) return rows;
  }
}
export function directoryExpertise(user: string, signal: AbortSignal) {
  return paged<Expertise>(
    { p_lookup: "expertise", user },
    (r) => r.topic_id,
    signal,
  );
}
export function directoryTopics(signal: AbortSignal) {
  return paged<Topic>(
    { p_lookup: "topics", parents: false },
    (r) => r.id,
    signal,
  );
}
export function directoryParents(signal: AbortSignal) {
  return paged<
    Pick<Topic, "id" | "label_de" | "label_en"> & { archived_at: string | null }
  >({ p_lookup: "topics", parents: true }, (r) => r.id, signal);
}
