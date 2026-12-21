import type { QueryClient } from "@tanstack/react-query";
import { commissionKeys } from "../commercial/commission-api";
import { refreshJobState } from "../jobs/lifecycle-api";
import type { CourseJsonImportResult } from "../../../frontend/shared/courses/course-json-import-review.ts";
export * from "../../../frontend/shared/courses/course-json-import-review.ts";

/** Invalidate each affected workspace once per completed import action. */
export function invalidateCourseJsonImports(
  client: QueryClient,
  actor: string,
  receipts: readonly CourseJsonImportResult[],
) {
  if (!receipts.length) return;
  if (receipts.some((receipt) => receipt.job_id)) {
    void refreshJobState(client);
    return;
  }
  void client.invalidateQueries({ queryKey: ["operations"] });
  if (receipts.some((receipt) => receipt.course_run_id))
    void client.invalidateQueries({ queryKey: ["course-workspaces"] });
  if (receipts.some((receipt) => receipt.client_request_id))
    void client.invalidateQueries({ queryKey: commissionKeys.requests(actor) });
}
