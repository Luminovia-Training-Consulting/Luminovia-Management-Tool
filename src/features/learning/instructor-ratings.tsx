import { useId } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { ErrorState, Loading, Notice } from "../../components/common";
import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { requireOnline, useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { instructorRatingOverviewSchema } from "./instructor-rating-schema";
import { LecturerRating } from "./lecturer-rating";
import "./instructor-ratings-i18n";

/** Show current course instructors and their scores within one authorized company. */
export function InstructorRatings({
  actor,
  organisationId,
}: {
  actor: string;
  organisationId: string;
}) {
  const { t } = useTranslation("instructorRatings");
  const online = useOnline();
  const headingId = useId();
  const ratings = useQuery({
    queryKey: ["course-instructor-rating-overview", actor, organisationId],
    enabled: online,
    gcTime: 0,
    retry: false,
    refetchInterval: 30000,
    queryFn: async ({ signal }) => {
      requireOnline();
      const { data, error } = await db()
        .rpc("course_instructor_rating_overview", {
          p_organisation_id: organisationId,
        })
        .abortSignal(signal);
      if (error) throw error;
      return instructorRatingOverviewSchema.parse(data);
    },
  });

  return (
    <section
      className="panel learning-panel min-w-0"
      aria-labelledby={headingId}
    >
      <h2 id={headingId}>{t("heading")}</h2>
      <p className="muted">{t("basis")}</p>
      {!online ? (
        <Notice>{t("offline")}</Notice>
      ) : ratings.isError ? (
        isDatabasePermissionDenied(ratings.error) ? (
          <Notice>{t("unavailable")}</Notice>
        ) : (
          <ErrorState retry={() => void ratings.refetch()} />
        )
      ) : ratings.isPending || !ratings.isFetchedAfterMount ? (
        <Loading />
      ) : ratings.data.length === 0 ? (
        <p>{t("empty")}</p>
      ) : (
        <ul className="divide-y" role="list">
          {ratings.data.map((lecturer) => (
            <li
              key={lecturer.lecturer_id}
              className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-3"
            >
              <strong className="min-w-0 [overflow-wrap:anywhere]">
                {lecturer.lecturer_name.trim() || t("unnamed")}
              </strong>
              <LecturerRating
                average={lecturer.average_score}
                count={lecturer.rating_count}
              />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
