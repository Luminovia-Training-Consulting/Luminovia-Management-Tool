import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { Button } from "../../components/ui/button";
import { trainingBlockReviewQuery, type TrainingBlockReview } from "./api";
import {
  TrainingBlockDocuments,
  TrainingBlockNominalDuration,
  TrainingBlockSummary,
} from "./job";

export function TrainingBlockCourseDetails({
  detail,
  nativeDescription,
}: {
  detail: TrainingBlockReview;
  nativeDescription?: string;
}) {
  const { i18n } = useTranslation();
  const de = i18n.language.startsWith("de");
  const text = (german: string, english: string) => (de ? german : english);
  return (
    <>
      <section className="panel section-stack">
        <h2>{text("Lehrblockdaten", "Teaching block details")}</h2>
        <TrainingBlockSummary detail={detail} />
        <TrainingBlockNominalDuration detail={detail} />
        {detail.management && !detail.code && detail.provisional_code && (
          <p>
            {text("Vorläufiges Kürzel", "Provisional code")}:{" "}
            {detail.provisional_code}
          </p>
        )}
        {detail.management && detail.status === "draft" && (
          <p>
            {text("Durchführung", "Delivery")}:{" "}
            {detail.delivery_type === "online"
              ? text("Online", "Online")
              : detail.delivery_type === "onsite"
                ? text("Vor Ort", "On-site")
                : text("Prüfung ausstehend", "Pending review")}
          </p>
        )}
        {detail.management &&
          detail.description &&
          detail.description !== nativeDescription && (
            <div>
              <h3>
                {text(
                  "Kursbeschreibung zur Prüfung",
                  "Course description for review",
                )}
              </h3>
              <p className="preserve-text">{detail.description}</p>
            </div>
          )}
        <div>
          <Button asChild variant="secondary">
            <Link to={`/jobs/${encodeURIComponent(detail.job_id)}`}>
              {detail.management && detail.status === "draft"
                ? text(
                    "Lehrblock zur Freigabe prüfen",
                    "Review teaching block for publication",
                  )
                : text(
                    "Zugehörigen Lehrauftrag öffnen",
                    "Open linked teaching assignment",
                  )}
            </Link>
          </Button>
        </div>
      </section>
      <TrainingBlockDocuments detail={detail} />
    </>
  );
}

export function AuthorizedTrainingBlockCourseDetails({
  actor,
  jobId,
  nativeDescription,
}: {
  actor: string;
  jobId: string;
  nativeDescription: string;
}) {
  const review = useQuery({
    ...trainingBlockReviewQuery(actor, jobId),
    staleTime: 0,
    refetchOnMount: "always",
  });
  if (!review.isSuccess || !review.isFetchedAfterMount || !review.data)
    return null;
  return (
    <TrainingBlockCourseDetails
      detail={review.data}
      nativeDescription={nativeDescription}
    />
  );
}
