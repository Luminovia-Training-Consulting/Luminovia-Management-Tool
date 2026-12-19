/** Exact server-authorized destinations; revocation errors never retain cached links. */
import type { ReactNode } from "react";
import { ChevronDown } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useLocation } from "react-router-dom";
import { z } from "zod";
import { db } from "../../lib/supabase";
import { portalInternalEdition } from "../../lib/installation-brand";
import { Button } from "../../components/ui/button";
import { Notice } from "../../components/common";
import { useDismissibleDisclosure } from "../../components/use-dismissible-disclosure";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { courseCardReadinessQuery } from "../readiness/api";
import "./related-navigation-i18n";

const relatedSchema = z.object({
  course_id: z.uuid().nullable(),
  rooms: z.array(
    z.object({
      id: z.uuid(),
      kind: z.enum(["lecturer_course", "participant_course"]),
    }),
  ),
});

export function JobRelatedNavigation({
  actor,
  jobId,
  actions,
}: {
  actor: string;
  jobId: string;
  actions?: ReactNode;
}) {
  const { t } = useTranslation("jobRelated");
  const { key } = useLocation();
  const lmsAvailability = useInternalLmsAvailability();
  const lmsAvailable = !portalInternalEdition || lmsAvailability === true;
  const disclosure = useDismissibleDisclosure(key);
  const query = useQuery({
    queryKey: ["job-related-navigation", actor, jobId],
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("job_related_navigation", { p_job_id: jobId })
        .abortSignal(signal);
      if (error) throw error;
      return relatedSchema.parse(data);
    },
    retry: false,
    refetchInterval: 10000,
  });
  const related = query.isSuccess ? query.data : undefined;
  const rawCourseId = related?.course_id ?? null;
  const readiness = useQuery({
    ...courseCardReadinessQuery(actor, rawCourseId ? [rawCourseId] : []),
    enabled: Boolean(rawCourseId),
    refetchInterval: 30000,
  });
  const readinessCard =
    rawCourseId && readiness.isSuccess
      ? readiness.data.find((card) => card.id === rawCourseId)
      : undefined;
  const courseId = lmsAvailable ? rawCourseId : null;
  const rooms = related?.rooms.filter(
    ({ kind }) => lmsAvailable || kind === "lecturer_course",
  );
  if (
    !query.isError &&
    !actions &&
    !courseId &&
    !readinessCard &&
    !rooms?.length
  )
    return null;
  return (
    <nav aria-label={t("related")} className="page-actions job-related-actions">
      {actions}
      {query.isError && (
        <Notice kind="error">
          {t("unavailable")}{" "}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => void query.refetch()}
          >
            {t("retry")}
          </Button>
        </Notice>
      )}
      {readinessCard && (
        <Button asChild variant="secondary">
          <Link to={`/readiness/${readinessCard.id}`}>
            {t("readiness")}{" "}
            <span className="badge">
              {`${readinessCard.completed_count}/${readinessCard.applicable_count}`}
            </span>
          </Link>
        </Button>
      )}
      {courseId && (
        <Button asChild variant="secondary">
          <Link to={`/courses/${courseId}/workspace`}>{t("course")}</Link>
        </Button>
      )}
      {Boolean(rooms?.length) && (
        <details {...disclosure.attributes} className="job-related-menu">
          <summary className="button button-secondary">
            {t(lmsAvailable ? "courseTools" : "assignmentChats")}
            <ChevronDown size={16} aria-hidden="true" />
          </summary>
          <ul>
            {rooms?.map((room) => (
              <li key={room.id}>
                <Link to={`/chats?room=${room.id}`}>{t(room.kind)}</Link>
              </li>
            ))}
          </ul>
        </details>
      )}
    </nav>
  );
}
