/** Check matching destination records without transferring private course or assignment data. */
import type { Session } from "@supabase/supabase-js";
import {
  courseJsonMatchResults as result,
  type CourseJsonExistingCandidate,
} from "../../../frontend/shared/courses/course-json-batch-existing.ts";
export type {
  CourseJsonExistingCandidate,
  CourseJsonExistingMatch,
} from "../../../frontend/shared/courses/course-json-batch-existing.ts";
import { checkedMutationSession } from "../auth/mutation-session";
import { courseJsonFailure } from "./course-json-context";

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
  const { data, error, status } = await (signal
    ? request.abortSignal(signal)
    : request);
  if (error) courseJsonFailure(error, { status });
  await checkedMutationSession(actor, initial);
  signal?.throwIfAborted();
  return result.parse(data);
}
