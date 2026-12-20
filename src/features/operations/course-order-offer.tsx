/** Show existing price, assignment and publication actions within the course record. */
import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { money } from "../../lib/dates";
import { ownJobClaimQuery } from "../../lib/queries";
import { commissionAccessQuery } from "../commercial/commission-api";
import { JobPricingPanel } from "../commercial/pricing";
import { jobDetailQuery } from "../jobs/discovery-api";
import { lifecycleQuery } from "../jobs/lifecycle-api";
import { ManualAssignment } from "../jobs/manual-assignment";
import { PublishOfferDraft } from "../jobs/publish-draft";
import {
  hasConfirmedAssignment,
  needsOwnAllocation,
} from "./course-offer-status";
import type { CourseRun } from "./data";

type Offer = NonNullable<CourseRun["jobs"]>[number];

/** Read each offer and claim using its established actor-scoped permission boundary. */
export function CourseOrderOffer({
  actor,
  offer,
  canManage,
  canCorrectAssignment,
  teaching,
  archived,
  usesTrainingBlockReview = false,
  offerTypeUnavailable = false,
  fileActions,
}: {
  actor: string;
  offer: Offer;
  canManage: boolean;
  canCorrectAssignment: boolean;
  teaching: boolean;
  archived: boolean;
  usesTrainingBlockReview?: boolean;
  offerTypeUnavailable?: boolean;
  fileActions?: ReactNode;
}) {
  const { t, i18n } = useTranslation("operations");
  const { pathname, search, hash } = useLocation();
  const origin = { orderOrigin: { pathname, search, hash } };
  const ordinaryOffer = !usesTrainingBlockReview && !offerTypeUnavailable;
  const manageOffer = canManage && !archived;
  const activeOffer = offer.status === "published" || offer.status === "draft";
  const draftPricing =
    manageOffer &&
    ordinaryOffer &&
    offer.status === "draft" &&
    !offer.company_internal;
  const detail = useQuery({
    ...jobDetailQuery(actor, offer.id),
    enabled: canManage && ordinaryOffer && !offer.company_internal,
  });
  const lifecycle = useQuery({
    ...lifecycleQuery(actor, offer.id),
    enabled: manageOffer && ordinaryOffer && activeOffer,
  });
  const pricingAccess = useQuery({
    ...commissionAccessQuery(actor),
    enabled:
      draftPricing ||
      Boolean(
        manageOffer &&
        ordinaryOffer &&
        offer.company_internal &&
        offer.status === "filled",
      ),
  });
  const readClaim = teaching && needsOwnAllocation(offer, actor);
  const claim = useQuery({
    ...ownJobClaimQuery(actor, offer.id),
    enabled: readClaim,
  });
  const job =
    canManage && detail.isSuccess && !detail.data.dispatch_only
      ? detail.data
      : undefined;
  const assignment = lifecycle.isSuccess ? lifecycle.data : undefined;
  const hasConfirmedLecturer =
    hasConfirmedAssignment(offer) ||
    (assignment?.confirmed_count ?? 0) > 0 ||
    assignment?.claims.some(({ status }) => status === "confirmed");
  const canEditDraftPricing =
    draftPricing &&
    assignment?.can_edit &&
    !hasConfirmedLecturer &&
    (pricingAccess.data?.can_manage_gross ||
      pricingAccess.data?.can_manage_own_course_pricing);
  const canAssign =
    offer.status === "published" || assignment?.can_assign_unpublished;
  const ownTerms =
    readClaim && claim.isSuccess && claim.data?.status === "confirmed"
      ? claim.data
      : null;
  const lecturers = offer.job_claims?.flatMap(({ status, profiles }) =>
    status === "confirmed" && profiles?.display_name
      ? [profiles.display_name]
      : [],
  );

  if (!canManage && !ownTerms) return null;
  const jobPath = `/jobs/${encodeURIComponent(offer.id)}`;
  return (
    <section className="course-marketplace-state">
      <strong>{offer.title}</strong>
      {lecturers?.length ? (
        <span>
          {t("confirmedCourseLecturers", { names: lecturers.join(", ") })}
        </span>
      ) : null}
      {offer.company_internal ? (
        <span className="muted">
          {i18n.getFixedT(i18n.language, "platform")("internalStaffing")}
        </span>
      ) : (
        <>
          {ordinaryOffer && job && <JobPricingPanel job={job} />}
          {ownTerms && (
            <span>
              {t("courseOrderOwnFee", {
                amount: money(
                  ownTerms.total_amount,
                  ownTerms.currency,
                  i18n.language,
                ),
              })}
            </span>
          )}
        </>
      )}
      <div className="operations-actions">
        {assignment?.can_manage &&
          manageOffer &&
          ordinaryOffer &&
          (offer.company_internal || job) &&
          canAssign &&
          !hasConfirmedLecturer && (
            <ManualAssignment jobId={offer.id} version={assignment.version} />
          )}
        {manageOffer && ordinaryOffer && offer.status === "draft" && (
          <PublishOfferDraft
            jobId={offer.id}
            offerTitle={offer.title}
            triggerLabel={t("courseReviewPublication")}
          />
        )}
        {!usesTrainingBlockReview && (
          <Button asChild variant="secondary">
            <Link state={origin} to={jobPath}>
              {t("courseOrderOfferDetails")}
            </Link>
          </Button>
        )}
        {canCorrectAssignment && !archived && hasConfirmedLecturer && (
          <Button asChild variant="secondary">
            <Link to={`/changes?job=${encodeURIComponent(offer.id)}&new=1`}>
              {t("courseOrderCorrectScheduleOrFee")}
            </Link>
          </Button>
        )}
        {canEditDraftPricing && (
          <Button asChild variant="secondary">
            <Link state={origin} to={`${jobPath}#job-pricing`}>
              {t("courseOrderEditDraftFee")}
            </Link>
          </Button>
        )}
        {manageOffer &&
          (ordinaryOffer || usesTrainingBlockReview) &&
          (activeOffer || hasConfirmedLecturer) && (
            <Button asChild variant="secondary">
              <Link state={origin} to={`${jobPath}#job-allocation`}>
                {t("courseOrderManageStaffing")}
              </Link>
            </Button>
          )}
        {offer.company_internal &&
          manageOffer &&
          ordinaryOffer &&
          offer.status === "filled" &&
          pricingAccess.data?.can_manage_gross && (
            <Button asChild variant="secondary">
              <Link state={origin} to={`${jobPath}#job-pricing`}>
                {i18n.getFixedT(
                  i18n.language,
                  "commercial",
                )("internalCoursePriceTitle")}
              </Link>
            </Button>
          )}
      </div>
      {canManage && ordinaryOffer && fileActions}
    </section>
  );
}
