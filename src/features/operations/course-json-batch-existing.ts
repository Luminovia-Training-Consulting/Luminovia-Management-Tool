/** Check matching destination records without transferring private course or assignment data. */
import type { Session } from "@supabase/supabase-js";
import { z } from "zod";
import { checkedMutationSession } from "../auth/mutation-session";

const candidateKind = z.enum(["course_run", "job", "course_template"]);
const match = z.strictObject({
  id: z.uuid(),
  label: z.string(),
  kind: z.union([candidateKind, z.literal("client_request")]),
});
const result = z.record(z.string(), z.array(match).max(8));

export type CourseJsonExistingCandidate = {
  key: string;
  organisation_id: string | null;
  kind: z.infer<typeof candidateKind>;
  title: string;
  sessions: { starts_at: string; ends_at: string }[];
};
export type CourseJsonExistingMatch = z.infer<typeof match>;

/** Use the same actor for the initial review and its response, including after a refresh. */
export async function previewExistingCourseJsonItems(
  candidates: CourseJsonExistingCandidate[],
  initial: Session,
  signal?: AbortSignal,
) {
  if (!candidates.length) return {};
  signal?.throwIfAborted();
  const actor = initial.user.id;
  const { client, session } = await checkedMutationSession(actor, initial);
  signal?.throwIfAborted();
  const request = client
    .rpc("course_json_batch_existing", { p_items: candidates })
    .setHeader("Authorization", `Bearer ${session.access_token}`);
  const { data, error } = await (signal
    ? request.abortSignal(signal)
    : request);
  if (error) throw error;
  await checkedMutationSession(actor, initial);
  signal?.throwIfAborted();
  return result.parse(data);
}
