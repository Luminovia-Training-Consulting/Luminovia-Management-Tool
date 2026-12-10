import { queryOptions } from "@tanstack/react-query";
import { z } from "zod";
import { db } from "../../lib/supabase";

export const courseJsonLecturerCandidateLimit = 30;
const candidateSchema = z
  .array(z.strictObject({ id: z.uuid(), display_name: z.string() }))
  .max(courseJsonLecturerCandidateLimit);

const candidateKey = (actor: string) =>
  ["course-json-lecturer-candidates", actor] as const;

/** Scope roster and marketplace invalidation to candidates affected by the company change. */
export function courseJsonLecturerCandidateScope(
  actor: string,
  organisation: string,
  audience: "roster" | "marketplace",
) {
  return {
    queryKey: candidateKey(actor),
    predicate: ({ queryKey }: { queryKey: readonly unknown[] }) => {
      const destinations = queryKey[audience === "roster" ? 2 : 3];
      return Array.isArray(destinations) && destinations.includes(organisation);
    },
  };
}

/** Read only the names and IDs the current staff account can select for its import destinations. */
export function courseJsonLecturerCandidatesQuery(
  actor: string,
  rosterOrganisations: readonly string[],
  marketplaceOrganisations: readonly string[],
  search: string,
) {
  const roster = [...new Set(rosterOrganisations)].sort();
  const marketplace = [...new Set(marketplaceOrganisations)].sort();
  return queryOptions({
    queryKey: [...candidateKey(actor), roster, marketplace, search],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_json_lecturer_candidates", {
          p_roster_organisation_ids: roster,
          p_marketplace_organisation_ids: marketplace,
          p_search: search,
          p_limit: courseJsonLecturerCandidateLimit,
        })
        .abortSignal(signal);
      if (error) throw error;
      return candidateSchema.parse(data);
    },
    retry: false,
  });
}
