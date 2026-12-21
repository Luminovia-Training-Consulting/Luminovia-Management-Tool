/**
 * Per-job references and explicitly shared contact details. Actor-scoped reads never
 * fetch the internal customer directory; writes retain reviewed versions and retry IDs.
 */
import { queryOptions } from "@tanstack/react-query";
import {
  briefingValuesSchema,
  briefingWebUrl,
  responseSchema,
  type BriefingValues,
  type JobBriefingData,
} from "../../../frontend/shared/jobs/briefing.ts";
export * from "../../../frontend/shared/jobs/briefing.ts";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";

/** Scope cached contact data to both the authenticated actor and the concrete job. */
export const briefingKey = (actor: string, job: string) =>
  ["job-briefing", actor, job] as const;

/** Access denial must stop retries and hide any previously retained response. */
export function briefingDenied(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    ["42501", "PGRST301", "PGRST302"].includes(String(error.code))
  );
}

/** Read only the server-authorized projection, with cancellation and bounded freshness polling. */
export const briefingQuery = (actor: string, job: string) =>
  queryOptions({
    queryKey: briefingKey(actor, job),
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("job_briefing", { p_job_id: job })
        .abortSignal(signal);
      if (error) throw error;
      return responseSchema.parse(data) as JobBriefingData;
    },
    retry: (count, error) => !briefingDenied(error) && count < 1,
    refetchInterval: ({ state }) =>
      briefingDenied(state.error) ? false : 30000,
  });

/** Normalize an explicit draft and require actual online server confirmation before returning saved state. */
export async function saveBriefing(
  job: string,
  version: number,
  request: string,
  values: BriefingValues,
): Promise<JobBriefingData> {
  requireOnline();
  const payload = briefingValuesSchema.parse(values);
  // Send the URL parser's canonical authority (including IDNA/IPv4 spelling) so
  // PostgreSQL can enforce an ASCII authority without rejecting valid IDN input.
  // The same reviewed draft always produces the same idempotency-bound payload.
  if (payload.reference_url)
    payload.reference_url = briefingWebUrl(payload.reference_url)!;
  const { data, error } = await db().rpc("save_job_briefing", {
    p_job_id: job,
    p_expected_version: version,
    p_request_id: request,
    p_payload: payload,
  });
  if (error) throw error;
  const confirmed = responseSchema.parse(data) as JobBriefingData;
  if (confirmed.version <= version) throw new Error("unconfirmed_briefing");
  return confirmed;
}
