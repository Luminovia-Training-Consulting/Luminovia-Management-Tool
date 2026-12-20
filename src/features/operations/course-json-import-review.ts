/** Shared review and cache handling for single-file and batch course JSON imports. */
import type {
  CourseJsonExistingCandidate,
  CourseJsonExistingMatch,
} from "./course-json-batch-existing";
import type { QueryClient } from "@tanstack/react-query";
import { commissionKeys } from "../commercial/commission-api";
import { isCourseJsonSessionFailure } from "./course-json-session";
import { courseJsonContext } from "./course-json-context";
import { refreshJobState } from "../jobs/lifecycle-api";
import type {
  CourseJsonImportReceipt,
  CourseJsonPackage,
} from "./course-json-package";

export type CourseJsonImportResult = CourseJsonImportReceipt & {
  client_request_id?: string | null;
};

/** A linked package can match either an existing course run or its related offer. */
export function courseJsonMatchCandidates(
  key: string,
  { course, run, offer }: CourseJsonPackage,
  organisation_id: string | null,
): CourseJsonExistingCandidate[] {
  const sessions =
    run?.sessions.map(({ starts_at, ends_at }) => ({ starts_at, ends_at })) ??
    [];
  if (!run)
    return [
      {
        key: `${key}:course_template`,
        organisation_id,
        kind: "course_template",
        title: course.title,
        sessions,
      },
    ];
  const candidates: CourseJsonExistingCandidate[] = [];
  if (!offer || offer.linked_course)
    candidates.push({
      key: `${key}:course_run`,
      organisation_id,
      kind: "course_run",
      title: course.title,
      sessions,
    });
  if (offer)
    candidates.push({
      key: `${key}:job`,
      organisation_id,
      kind: "job",
      title: offer.title ?? course.title,
      sessions,
    });
  return candidates;
}

/** Open a current, actor-visible record returned by matching. */
export function courseJsonExistingMatchHref({
  kind,
  id,
}: CourseJsonExistingMatch) {
  switch (kind) {
    case "course_template":
      return `/courses?tab=templates&template=${id}`;
    case "course_run":
      return `/courses?run=${id}`;
    case "job":
      return `/jobs/${id}`;
    case "client_request":
      return "/courses";
  }
}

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

/** Match native offer timing before review while leaving course-only archives importable. */
export function getCourseJsonTimingIssue({ run, offer }: CourseJsonPackage) {
  if (!offer || !run) return undefined;
  const now = Date.now();
  const firstStart = Math.min(
    ...run.sessions.map(({ starts_at }) => Date.parse(starts_at)),
  );
  if (offer.publication === "recorded")
    return firstStart <= now ? undefined : "recordedScheduleInvalid";
  if (firstStart <= now) return "invalidOfferSchedule";
  if (offer.claim_deadline) {
    const deadline = Date.parse(offer.claim_deadline);
    if (deadline <= now || deadline > firstStart) return "invalidDeadline";
  }
  return undefined;
}

/** Map confirmed native refusals so an unchanged retry never presents them as an uncertain response. */
export function getCourseJsonRejection(error: unknown) {
  if (isCourseJsonSessionFailure(error)) return "batchImportSession";
  const forbidden =
    courseJsonContext(error).status === 403 ||
    (error instanceof Error && error.message === "access_denied") ||
    (error &&
      typeof error === "object" &&
      "code" in error &&
      (error.code === "42501" || error.code === "PT403"));
  if (
    error instanceof Error &&
    error.message === "course_json_duplicate_reviewed_item"
  )
    return "batchExistingConflict";
  if (
    error instanceof Error &&
    error.message === "course_json_parallel_base_not_imported"
  )
    return "batchParallelBasePending";
  if (
    typeof error !== "object" ||
    !error ||
    !("code" in error) ||
    !("message" in error)
  )
    return forbidden ? "batchImportAccess" : undefined;
  if (
    error.code === "PT409" &&
    error.message === "internal_course_price_conflict"
  )
    return "internalPriceConflict";
  if (
    error.code === "22023" &&
    error.message === "course_json_internal_price_invalid"
  )
    return "internalPriceInvalid";
  if (error.code === "PT409" && error.message === "course_json_existing_match")
    return "batchExistingConflict";
  if (error.code === "PT410" && error.message === "course_json_targets_removed")
    return "batchTargetsRemoved";
  if (error.code === "PT409" && error.message === "course_json_targets_partial")
    return "batchTargetsPartial";
  if (
    error.code === "PT409" &&
    error.message ===
      "Course exchange request changed or is no longer available"
  )
    return "batchReceiptUnavailable";
  if (error.code === "54000" && error.message === "Request rate limit reached")
    return "batchRequestLimit";
  if (
    error.code === "PT403" &&
    error.message === "Company framework contract required"
  )
    return "batchFrameworkRequired";
  if (error.code === "42501" && "details" in error) {
    switch (error.details) {
      case "course_json_access":
        return "batchManagementAccess";
      case "course_json_topics":
        return "batchTopicsAccess";
      case "course_json_course":
        return "batchCourseAccess";
      case "course_json_offer":
        return "batchOfferAccess";
      case "course_json_material":
        return "batchMaterialAccess";
    }
  }
  if (forbidden) return "batchImportAccess";
  if (error.code === "PGRST202" || error.code === "42883")
    return "batchImportUnavailable";
  if (error.code !== "22023") return undefined;
  switch (error.message) {
    case "course_json_course_invalid":
      return "invalidCourseData";
    case "course_json_offer_invalid":
      return "invalidOfferData";
    case "course_json_material_invalid":
      return "invalidMaterialData";
    case "course_json_recorded_terms_invalid":
      return "recordedTermsInvalid";
    case "course_json_recorded_schedule_invalid":
      return "recordedScheduleInvalid";
    case "course_json_assignee_unresolved":
      return "assigneeNotFound";
    case "course_json_assignee_ineligible":
      if ("details" in error) {
        if (error.details === "prerequisite_missing")
          return "assigneePrerequisites";
        if (error.details === "conflict") return "assigneeScheduleConflict";
      }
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
    case "course_json_delivery_config_invalid":
      return "invalidDeliveryPlan";
    case "course_json_delivery_meeting_required":
      return "publishNeedsMeeting";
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

export function courseJsonExportReason(error: unknown) {
  const reason = getCourseJsonRejection(error);
  if (reason === "batchImportSession") return "exportSession";
  if (reason === "splitScheduleExport" || reason === "companyPricingExport")
    return reason;
  if (reason === "batchImportUnavailable") return "exportUnavailable";
  if (
    reason === "batchImportAccess" ||
    reason === "batchManagementAccess" ||
    reason === "batchTopicsAccess" ||
    reason === "batchCourseAccess" ||
    reason === "batchMaterialAccess" ||
    reason === "batchOfferAccess"
  )
    return "exportAccess";
  if (error instanceof Error) {
    if (error.message === "course_json_material_limit")
      return "catalogueExportMaterialLimit";
    if (error.message === "course_json_material_changed")
      return "exportAttachmentChanged";
    if (error.message === "course_json_export_source") return "exportSource";
  }
  return "exportError";
}
