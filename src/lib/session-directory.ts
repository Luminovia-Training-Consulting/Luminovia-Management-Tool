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

export async function paged<T>(
  args: Record<string, unknown>,
  key: (row: T) => string,
  signal: AbortSignal,
  route:
    | "session_directory"
    | "organisation_directory"
    | "course_library" = "session_directory",
) {
  const limit =
    route === "session_directory"
      ? 500
      : route === "course_library" && args.p_lookup === "templates"
        ? 50
        : 250;
  const rows: T[] = [];
  let after: string | undefined;
  for (;;) {
    const page = await nativeRead<T[]>(route, { ...args, after }, signal);
    if (page === undefined && !after) return undefined;
    if (!Array.isArray(page) || page.length > limit)
      throw new Error("invalid_directory_page");
    for (const row of page) {
      const id = key(row);
      if (!id || (after && after >= id))
        throw new Error("invalid_directory_cursor");
      rows.push(row);
      after = id;
    }
    if (page.length < limit) return rows;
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

export async function companyDirectory<T extends { id: string; name: string }>(
  args:
    | { p_lookup: "contacts"; company: string }
    | { p_lookup: "companies"; active: boolean },
  signal: AbortSignal,
) {
  const rows = await paged<T>(
    args,
    (row) => row.id,
    signal,
    "organisation_directory",
  );
  const names = new Intl.Collator("de");
  return rows?.sort((a, b) => names.compare(a.name, b.name));
}
