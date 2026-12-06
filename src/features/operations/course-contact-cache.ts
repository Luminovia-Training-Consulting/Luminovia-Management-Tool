/** Refresh the projections in which a course or employer contact can appear. */
import type { QueryClient } from "@tanstack/react-query";

/** Re-read authorised projections for this actor after a confirmed contact edit. */
export function refreshCourseContactViews(client: QueryClient, actor: string) {
  return Promise.all(
    [
      "course-workspace",
      "job-briefing",
      "job-lifecycle",
      "teaching-day",
      "readiness",
      "course-start",
    ].map((view) => client.invalidateQueries({ queryKey: [view, actor] })),
  );
}
