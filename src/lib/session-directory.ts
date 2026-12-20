import { db } from "./supabase";
import { nativeRead } from "./native-read";
import type { Expertise, Profile, Topic } from "./types";

type Summary = Pick<Profile, "id" | "display_name" | "active">;
export function directoryProfile(
  user: string,
  details: true,
  signal: AbortSignal,
): Promise<Profile | null>;
export function directoryProfile(
  user: string,
  details: boolean,
  signal: AbortSignal,
): Promise<Summary | null>;
export async function directoryProfile(
  user: string,
  details: boolean,
  signal: AbortSignal,
): Promise<Summary | null> {
  const row = await nativeRead<Profile | null>(
    "session_directory",
    { p_lookup: "profile", user, details },
    signal,
  );
  if (!import.meta.env.PORTAL_STORAGE_ONLY && row === undefined) {
    const fields = details
      ? "id,display_name,active,bio_de,bio_en,phone,time_zone,locale,luminovia_user_id"
      : "id,display_name,active";
    const { data, error } = await db()
      .from("profiles")
      .select<string, Summary>(fields)
      .eq("id", user)
      .abortSignal(signal)
      .maybeSingle();
    if (error) throw error;
    return data;
  }
  if (row === undefined) throw new Error("invalid_directory_profile");
  return row;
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
  return collectPages(limit, key, (after) =>
    nativeRead<T[]>(route, { ...args, after }, signal),
  );
}
async function collectPages<T>(
  limit: number,
  key: (row: T) => string,
  read: (after?: string) => Promise<T[] | undefined>,
) {
  const rows: T[] = [];
  let after: string | undefined;
  for (;;) {
    const page = await read(after);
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
export async function directoryExpertise(user: string, signal: AbortSignal) {
  let rows = await paged<Expertise>(
    { p_lookup: "expertise", user },
    (r) => r.topic_id,
    signal,
  );
  if (!import.meta.env.PORTAL_STORAGE_ONLY && rows === undefined) {
    // Older installations without session_directory still cap REST responses.
    // Keep every continuation scoped to the same person and ordered by topic.
    const limit = 500;
    rows = await collectPages<Expertise>(
      limit,
      (row) => row.topic_id,
      async (after) => {
        signal.throwIfAborted();
        const request = db()
          .from("lecturer_topics")
          .select("user_id,topic_id,verified,valid_until")
          .eq("user_id", user)
          .order("topic_id")
          .limit(limit);
        if (after) request.gt("topic_id", after);
        const { data, error } = await request.abortSignal(signal);
        signal.throwIfAborted();
        if (error) throw error;
        return data as Expertise[];
      },
    );
  }
  const expected = user.toLowerCase();
  if (!rows || rows.some((row) => row.user_id !== expected))
    throw new Error("invalid_directory_page");
  return rows;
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
