// @vitest-environment node
/** Check that committed JSON receipts refresh only the connected workspace projections. */
import { QueryClient } from "@tanstack/react-query";
import { expect, it, vi } from "vitest";
import { invalidateCourseJsonImports } from "./course-json-import-review";

const actor = "staff";
const courseReceipt = {
  template_id: "template",
  course_run_id: "course",
  job_id: null,
  published: false,
};
const affected = [
  ["operations", actor, "courses"],
  ["course-workspaces", actor],
  ["job-board", actor],
  ["job-lifecycle", actor, "job"],
  ["lecturer-finance", actor, "lecturer", "2030-01-01", "2030-12-31"],
];

it("refreshes the related finance and assignment cache once after a batch makes new jobs", () => {
  const cache = new QueryClient();
  const documents = ["documents", actor];
  for (const key of [...affected, documents]) cache.setQueryData(key, true);
  const invalidate = vi.spyOn(cache, "invalidateQueries");

  invalidateCourseJsonImports(cache, actor, [
    courseReceipt,
    {
      ...courseReceipt,
      job_id: "job",
      published: true,
    },
  ]);

  expect(invalidate).toHaveBeenCalledTimes(1);
  for (const key of affected)
    expect(cache.getQueryState(key)?.isInvalidated).toBe(true);
  expect(cache.getQueryState(documents)?.isInvalidated).toBe(false);
});

it("refreshes just course workspaces and the actor's company queue when no job was created", () => {
  const cache = new QueryClient();
  const requests = ["client-requests", actor];
  const unrelatedRequests = ["client-requests", "another-actor"];
  for (const key of [...affected, requests, unrelatedRequests])
    cache.setQueryData(key, true);

  invalidateCourseJsonImports(cache, actor, [
    {
      ...courseReceipt,
      client_request_id: "request",
    },
  ]);

  for (const key of [...affected.slice(0, 2), requests])
    expect(cache.getQueryState(key)?.isInvalidated).toBe(true);
  for (const key of [...affected.slice(2), unrelatedRequests])
    expect(cache.getQueryState(key)?.isInvalidated).toBe(false);
});
