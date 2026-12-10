/** Shared review and cache handling for single-file and batch course JSON imports. */
import type { QueryClient } from "@tanstack/react-query";
import { commissionKeys } from "../commercial/commission-api";
import type {
  CourseJsonImportReceipt,
  CourseJsonPackage,
} from "./course-json-package";

export type CourseJsonImportResult = CourseJsonImportReceipt & {
  client_request_id?: string | null;
};

/** Invalidate each affected workspace once per completed import action. */
export function invalidateCourseJsonImports(
  client: QueryClient,
  actor: string,
  receipts: readonly CourseJsonImportResult[],
) {
  if (!receipts.length) return;
  void client.invalidateQueries({ queryKey: ["operations"] });
  if (receipts.some((receipt) => receipt.course_run_id))
    void client.invalidateQueries({ queryKey: ["course-workspaces"] });
  if (receipts.some((receipt) => receipt.job_id))
    void client.invalidateQueries({ queryKey: ["jobs"] });
  if (receipts.some((receipt) => receipt.client_request_id))
    void client.invalidateQueries({ queryKey: commissionKeys.requests(actor) });
}

/** Match native offer timing before review while leaving course-only archives importable. */
export function getCourseJsonTimingIssue({ run, offer }: CourseJsonPackage) {
  if (!offer || !run) return undefined;
  const now = Date.now();
  const firstStart = Math.min(
    ...run.sessions.map(({ starts_at }) => Date.parse(starts_at)),
  );
  if (firstStart <= now) return "invalidOfferSchedule";
  if (offer.claim_deadline) {
    const deadline = Date.parse(offer.claim_deadline);
    if (deadline <= now || deadline > firstStart) return "invalidDeadline";
  }
  return undefined;
}

/** Map confirmed native refusals so an unchanged retry never presents them as an uncertain response. */
export function getCourseJsonRejection(error: unknown) {
  if (
    typeof error !== "object" ||
    !error ||
    !("code" in error) ||
    error.code !== "22023" ||
    !("message" in error)
  )
    return undefined;
  switch (error.message) {
    case "course_json_assignee_unresolved":
      return "assigneeNotFound";
    case "course_json_assignee_ineligible":
      return "assigneeIneligible";
    case "course_json_offer_deadline_invalid":
      return "invalidDeadline";
    case "course_json_offer_schedule_invalid":
      return "invalidOfferSchedule";
    case "course_json_price_quantity_invalid":
      return "invalidPriceQuantity";
    case "course_json_price_total_invalid":
      return "invalidPriceTotal";
    case "course_json_offer_location_invalid":
      return "invalidOfferLocation";
    case "course_json_training_gross_required":
      return "invalidCompensationPricing";
    case "course_json_training_session_unmatched":
      return "unmatchedCompensationSession";
    case "course_json_training_delivery_mismatch":
      return "unmatchedCompensationDelivery";
    case "course_json_delivery_venue_unavailable":
      return "unmatchedVenue";
    case "course_json_delivery_session_invalid":
      return "unmatchedDeliverySession";
    case "Course topics must each match one active destination topic":
    case "course_json_offer_topics_unresolved":
      return "unmatchedTopics";
    case "course_json_offer_split_schedule_unsupported":
      return "splitScheduleExport";
    case "course_json_offer_company_pricing_unsupported":
      return "companyPricingExport";
    default:
      return undefined;
  }
}
