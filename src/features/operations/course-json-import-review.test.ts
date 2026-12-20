// @vitest-environment node
/** Check that committed JSON receipts refresh only the connected workspace projections. */
import { QueryClient } from "@tanstack/react-query";
import { expect, it, vi } from "vitest";
import {
  getCourseJsonRejection,
  invalidateCourseJsonImports,
} from "./course-json-import-review";

it.each([
  new Error("account_changed"),
  { code: "PT401", message: "Unauthorized" },
  { code: "PGRST301", message: "Invalid JWT" },
  { code: "PGRST302", message: "Missing session" },
])("identifies session failures (%o)", (error) => {
  expect(getCourseJsonRejection(error)).toBe("batchImportSession");
});

it.each([
  { code: "PT403", message: "Forbidden" },
  { code: "42501", message: "Insufficient privileges" },
])("distinguishes access failures from uncertain responses (%o)", (error) => {
  expect(getCourseJsonRejection(error)).toBe("batchImportAccess");
});

it("preserves the more specific contract refusal and unknown network result", () => {
  expect(
    getCourseJsonRejection({
      code: "PT403",
      message: "Company framework contract required",
    }),
  ).toBe("batchFrameworkRequired");
  expect(
    getCourseJsonRejection(new TypeError("Failed to fetch")),
  ).toBeUndefined();
});

it.each([
  ["course_json_access", "batchManagementAccess"],
  ["course_json_topics", "batchTopicsAccess"],
  ["course_json_course", "batchCourseAccess"],
  ["course_json_offer", "batchOfferAccess"],
  ["course_json_material", "batchMaterialAccess"],
  ["unknown", "batchImportAccess"],
])("recognizes the denied import step %s", (details, expected) => {
  expect(
    getCourseJsonRejection({
      code: "42501",
      message: "Insufficient privileges",
      details,
    }),
  ).toBe(expected);
});

it.each([
  ["course_json_course_invalid", "invalidCourseData"],
  ["course_json_offer_invalid", "invalidOfferData"],
  ["course_json_material_invalid", "invalidMaterialData"],
  ["course_json_delivery_config_invalid", "invalidDeliveryPlan"],
  ["course_json_delivery_meeting_required", "publishNeedsMeeting"],
])("distinguishes a server validation error in %s", (message, key) => {
  expect(getCourseJsonRejection({ code: "22023", message })).toBe(key);
});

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
