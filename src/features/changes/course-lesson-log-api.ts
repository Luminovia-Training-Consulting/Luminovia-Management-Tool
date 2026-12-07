/** Actor-scoped class log reads and explicit version-bound lecturer signatures. */
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { requireOnline } from "../../lib/online";
import { db } from "../../lib/supabase";

import {
  lessonLogItemSchema,
  lessonLogPageSchema,
  signedLessonSchema,
  type LessonLogItem,
  type LessonLogScope,
} from "./course-lesson-log-schema";

type Cursor = Pick<LessonLogItem, "session_id" | "scheduled_start">;

export const lessonLogKey = (actor: string) =>
  ["course-lesson-log", actor] as const;

/** Continue the exact current portfolio at its last scheduled interval/ID. */
export const lessonLogListQuery = (
  actor: string,
  scope: LessonLogScope,
  courseRunId?: string,
) =>
  infiniteQueryOptions({
    queryKey: [...lessonLogKey(actor), "list", scope, courseRunId ?? null],
    initialPageParam: undefined as Cursor | undefined,
    queryFn: async ({ signal, pageParam }) => {
      const { data, error } = await db()
        .rpc("course_lesson_log_list", {
          p_scope: scope,
          p_before_at: pageParam?.scheduled_start ?? null,
          p_before_id: pageParam?.session_id ?? null,
          p_limit: 25,
          ...(courseRunId && { p_course_run_id: courseRunId }),
        })
        .abortSignal(signal);
      if (error) throw error;
      return lessonLogPageSchema.parse(data);
    },
    getNextPageParam: (last) => (last.has_more ? last.items.at(-1) : undefined),
    retry: false,
  });

/** The database, rather than the list or booking URL, checks current access again. */
export const lessonLogDetailQuery = (actor: string, session: string) =>
  queryOptions({
    queryKey: [...lessonLogKey(actor), "detail", session],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_lesson_log_detail", { p_session_id: session })
        .abortSignal(signal);
      if (error) throw error;
      return lessonLogItemSchema.parse(data);
    },
    retry: false,
  });

/** Only the server can attribute or timestamp a signature. */
export async function signLessonLog(
  source: LessonLogItem,
  entry: { topic: string; description: string },
  requestId: string,
) {
  requireOnline();
  const { data, error } = await db().rpc("sign_course_lesson_log", {
    p_session_id: source.session_id,
    p_expected_revision: source.expected_revision,
    p_expected_start: source.scheduled_start,
    p_expected_end: source.scheduled_end,
    p_topic: entry.topic,
    p_description: entry.description,
    p_request_id: requestId,
  });
  if (error) throw error;
  return signedLessonSchema.parse(data);
}
