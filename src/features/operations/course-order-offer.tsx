/** Show existing price, assignment and publication actions within the course record. */
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import { money } from "../../lib/dates";
import { ownJobClaimQuery } from "../../lib/queries";
import { JobPricingPanel } from "../commercial/pricing";
import { jobDetailQuery } from "../jobs/discovery-api";
import { lifecycleQuery } from "../jobs/lifecycle-api";
import { ManualAssignment } from "../jobs/manual-assignment";
import { PublishOfferDraft } from "../jobs/publish-draft";
import type { CourseRun } from "./data";

type Offer = NonNullable<CourseRun["jobs"]>[number];

/** Read each offer and claim using its established actor-scoped permission boundary. */
export function CourseOrderOffer({
  actor,
  offer,
  canManage,
  teaching,
  archived,
  usesTrainingBlockReview = false,
}: {
  actor: string;
  offer: Offer;
  canManage: boolean;
  teaching: boolean;
  archived: boolean;
  usesTrainingBlockReview?: boolean;
}) {
  const { t, i18n } = useTranslation("operations");
  const detail = useQuery({
    ...jobDetailQuery(actor, offer.id),
    enabled: canManage,
  });
  const lifecycle = useQuery({
    ...lifecycleQuery(actor, offer.id),
    enabled:
      canManage &&
      !usesTrainingBlockReview &&
      !archived &&
      (offer.status === "published" || offer.status === "draft"),
  });
  const claim = useQuery({
    ...ownJobClaimQuery(actor, offer.id),
    enabled: teaching,
  });
  const job = detail.isSuccess ? detail.data : undefined;
  const assignment = lifecycle.isSuccess ? lifecycle.data : undefined;
  const hasConfirmedLecturer =
    assignment &&
    ((assignment.confirmed_count ?? 0) > 0 ||
      assignment.claims.some(({ status }) => status === "confirmed"));
  const canAssign =
    offer.status === "published" || assignment?.can_assign_unpublished;
  const ownTerms =
    claim.isSuccess && claim.data?.status === "confirmed" ? claim.data : null;
  const lecturers = offer.job_claims?.flatMap(({ status, profiles }) =>
    status === "confirmed" && profiles?.display_name
      ? [profiles.display_name]
      : [],
  );

  if (!canManage && !ownTerms) return null;
  return (
    <section className="course-marketplace-state">
      <strong>{offer.title}</strong>
      {lecturers?.length ? (
        <span>
          {t("confirmedCourseLecturers", { names: lecturers.join(", ") })}
        </span>
      ) : null}
      {offer.company_internal ? (
        <span>
          {i18n.getFixedT(i18n.language, "platform")("internalStaffing")}
        </span>
      ) : (
        <>
          {job && <JobPricingPanel job={job} openOnLink />}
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
          !usesTrainingBlockReview &&
          job &&
          canAssign &&
          !hasConfirmedLecturer && (
            <ManualAssignment
              jobId={job.id}
              version={assignment.version}
              published
            />
          )}
        {canManage &&
          !usesTrainingBlockReview &&
          !archived &&
          offer.status === "draft" && (
            <PublishOfferDraft
              jobId={offer.id}
              offerTitle={offer.title}
              triggerLabel={t("courseReviewPublication")}
            />
          )}
        {!usesTrainingBlockReview && (
          <Button asChild variant="secondary">
            <Link to={`/jobs/${offer.id}`}>{t("courseOrderOfferDetails")}</Link>
          </Button>
        )}
      </div>
    </section>
  );
}
