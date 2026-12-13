import type { QueryClient } from "@tanstack/react-query";

/** A successful change to an exam can alter this run's preparation checks.
 * Refresh only summaries that can include the run and the actor's views. */
export function refreshExamPreparation(
  queries: QueryClient,
  actor: string,
  run: string,
) {
  return Promise.all([
    queries.invalidateQueries({
      queryKey: ["course-workspace-navigation", actor, run],
    }),
    queries.invalidateQueries({
      queryKey: ["readiness", actor],
      predicate: ({ queryKey: [, , section, ids] }) =>
        section === run ||
        section === "overview" ||
        (section === "card-summary" && Array.isArray(ids) && ids.includes(run)),
    }),
    queries.invalidateQueries({
      queryKey: ["course-start", actor],
      predicate: ({ queryKey }) =>
        queryKey[2] === run || queryKey[2] === "upcoming",
    }),
  ]);
}
