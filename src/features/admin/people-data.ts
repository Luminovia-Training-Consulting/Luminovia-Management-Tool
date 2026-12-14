import {
  directoryProfile,
  directoryExpertise,
} from "../../lib/session-directory";
import { queryOptions } from "@tanstack/react-query";
import { db } from "../../lib/supabase";
import type { Expertise, Profile } from "../../lib/types";

type Summary = Pick<Profile, "id" | "display_name" | "active">;
type Details = Pick<Profile, "bio_de" | "bio_en" | "phone" | "time_zone">;
type ManagedProfile = Summary & Partial<Details>;

/** Separate cache entries keep contact details out of embedded qualification views. */
export function managedProfileQuery(
  actor: string,
  id: string,
  details: boolean,
) {
  return queryOptions({
    queryKey: ["admin-people", actor, id, details],
    queryFn: async ({ signal }): Promise<ManagedProfile[]> => {
      const profile = await directoryProfile(id, details, signal);
      if (profile !== undefined) return profile ? [profile] : [];
      const fields = details
        ? "id,display_name,active,bio_de,bio_en,phone,time_zone"
        : "id,display_name,active";
      const { data, error } = await db()
        .from("profiles")
        .select<string, ManagedProfile>(fields)
        .eq("id", id)
        .abortSignal(signal);
      if (error) throw error;
      return data ?? [];
    },
  });
}
export function managedExpertiseQuery(actor: string, id: string) {
  return queryOptions({
    queryKey: ["admin-expertise", actor, id],
    queryFn: async ({ signal }): Promise<Expertise[]> => {
      const skills = await directoryExpertise(id, signal);
      if (skills !== undefined) return skills;
      const { data, error } = await db()
        .from("lecturer_topics")
        .select("user_id,topic_id,verified,valid_until")
        .eq("user_id", id)
        .abortSignal(signal);
      if (error) throw error;
      return data ?? [];
    },
  });
}
