/**
 * Shared profile, current-capability, expertise and allocation queries. Feature-specific job discovery, exact details and pickers live in
 * features/jobs; actor keys and current database permissions remain authoritative.
 */
import { queryOptions } from "@tanstack/react-query";
import {
  directoryProfile,
  directoryExpertise,
  directoryTopics,
} from "./session-directory";
import { nativeRead } from "./native-read";
import { db } from "./supabase";
import type { Claim, Expertise, Profile, Topic } from "./types";

/** Read the requested profile under native RLS and key its cached result by identity. */
export const profileQuery = (id: string) =>
  queryOptions({
    queryKey: ["profile", id],
    queryFn: ({ signal }) => directoryProfile(id, true, signal),
  });
/** Read the get_my_permissions server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const permissionsQuery = (id: string) =>
  queryOptions({
    queryKey: ["permissions", id],
    refetchInterval: 30000,
    queryFn: async () => {
      const { data, error } = await db().rpc("get_my_permissions");
      if (error) throw error;
      return (data ?? []) as string[];
    },
  });
/** Read authorized topic rows through the native client and propagate read/access errors. */
export const topicsQuery = queryOptions({
  queryKey: ["topics"],
  queryFn: async ({ signal }) => {
    const topics = await directoryTopics(signal);
    if (import.meta.env.PORTAL_STORAGE_ONLY || topics !== undefined) {
      const collator = new Intl.Collator("de");
      return topics!.sort((a, b) => collator.compare(a.label_de, b.label_de));
    }
    const { data, error } = await db()
      .from("topics")
      .select("*")
      .order("label_de");
    if (error) throw error;
    return data as Topic[];
  },
});
/** Read lecturer_topics through the native client, propagate access/read failures and scope cached data to the actor and requested resource. */
export const expertiseQuery = (id: string) =>
  queryOptions({
    queryKey: ["expertise", id],
    queryFn: ({ signal }) => directoryExpertise(id, signal),
  });
/** Read the actor’s currently confirmed allocation for this job and its session snapshots. */
export const ownJobClaimQuery = (actor: string, jobId: string) =>
  queryOptions({
    queryKey: ["claims", actor, "job", jobId],
    queryFn: ({ signal }) => readOwnAllocation(actor, jobId, signal),
  });

export async function readOwnAllocation(
  actor: string,
  jobId: string,
  signal: AbortSignal,
  token?: string,
) {
  const indexed = await nativeRead<Claim | null>(
    "my_job_allocation",
    { p_actor: actor, p_job_id: jobId },
    signal,
    token,
  );
  if (import.meta.env.PORTAL_STORAGE_ONLY || indexed !== undefined)
    return indexed ?? null;
  const query = db()
    .from("job_claims")
    .select(
      "id,job_id,lecturer_id,status,amount,currency,rate_unit,total_amount,terms,terms_version,created_at,assignment_sessions(id,claim_id,released_at,starts_at,ends_at)",
    )
    .is("assignment_sessions.released_at", null)
    .eq("lecturer_id", actor)
    .eq("job_id", jobId)
    .eq("status", "confirmed")
    .abortSignal(signal);
  if (token) query.setHeader("Authorization", `Bearer ${token}`);
  const { data, error } = await query.maybeSingle<Claim>();
  if (error) throw error;
  return data;
}

/** Read user_roles through the native client, propagate access/read failures and scope cached data to the actor and requested resource. */
export const userRolesQuery = (id: string) =>
  queryOptions({
    queryKey: ["user-roles", id],
    queryFn: async ({ signal }) => {
      const roles = await nativeRead<string[]>(
        "session_directory",
        { p_lookup: "roles", user: id },
        signal,
      );
      if (import.meta.env.PORTAL_STORAGE_ONLY || roles !== undefined)
        return roles!;
      const result = await db()
        .from("user_roles")
        .select("role")
        .eq("user_id", id);
      if (result.error) throw result.error;
      return (result.data ?? []).map((row) => row.role as string);
    },
    refetchInterval: 30000,
  });

type ManagedProfile = Pick<Profile, "id" | "display_name" | "active"> &
  Partial<Pick<Profile, "bio_de" | "bio_en" | "phone" | "time_zone">>;

/** Keep private fields out of embedded qualification views and other actors' caches. */
export function managedProfileQuery(
  actor: string,
  id: string,
  details: boolean,
) {
  return queryOptions({
    queryKey: ["admin-people", actor, id, details],
    queryFn: async ({ signal }): Promise<ManagedProfile[]> => {
      const profile = await directoryProfile(id, details, signal);
      return profile ? [profile] : [];
    },
  });
}
export function managedExpertiseQuery(actor: string, id: string) {
  return queryOptions({
    queryKey: ["admin-expertise", actor, id],
    queryFn: ({ signal }): Promise<Expertise[]> =>
      directoryExpertise(id, signal),
  });
}
