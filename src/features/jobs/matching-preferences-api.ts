/** Parsing and online RPC access for teaching preferences and job requirements. */
import {
  preferences,
  requirements,
  type LecturerPreferences,
  type JobMatchingRequirements,
} from "../../../frontend/shared/jobs/matching.ts";
export * from "../../../frontend/shared/jobs/matching.ts";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";

export async function loadLecturerPreferences(signal: AbortSignal) {
  requireOnline();
  const { data, error } = await db()
    .rpc("own_lecturer_matching_preferences")
    .abortSignal(signal);
  if (error) throw error;
  return preferences.parse(data);
}

export async function saveLecturerPreferences(
  version: number,
  body: Omit<LecturerPreferences, "version">,
) {
  requireOnline();
  const { data, error } = await db().rpc("save_lecturer_matching_preferences", {
    p_expected_version: version,
    p_payload: body,
  });
  if (error) throw error;
  return preferences.parse(data);
}

export async function loadJobMatchingRequirements(
  job: string,
  signal: AbortSignal,
) {
  requireOnline();
  const { data, error } = await db()
    .rpc("job_matching_requirements", { p_job_id: job })
    .abortSignal(signal);
  if (error) throw error;
  return requirements.parse(data);
}

export async function saveJobMatchingRequirements(
  job: string,
  version: number,
  body: Pick<
    JobMatchingRequirements,
    "qualification_topics" | "teaching_languages" | "document_evidence_required"
  >,
) {
  requireOnline();
  const { data, error } = await db().rpc("save_job_matching_requirements", {
    p_job_id: job,
    p_expected_version: version,
    p_payload: body,
  });
  if (error) throw error;
  return requirements.parse(data);
}
