/** Show the next session per confirmed assignment and the next required preparation step. */
import { useCallback, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarDays } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { ErrorState, TextLink } from "../../components/common";
import { dateTime, money } from "../../lib/dates";
import { useDeadlineClock } from "../../lib/deadline-clock";
import { jobDashboardQuery } from "../jobs/discovery-api";
import type { jobDashboardSchema } from "../jobs/discovery-schema";
import {
  dashboardAssignmentFeesQuery,
  dashboardNextCoursePreparationQuery,
} from "./personal-api";
import "../readiness/i18n";
import type { z } from "zod";

type Assignments = z.infer<typeof jobDashboardSchema>["next_assignments"];

/** Join only an already-confirmed assignment to the actor's current course projection. */
function NextPreparation({ actor, job }: { actor: string; job: string }) {
  const { t } = useTranslation(["dashboard", "readiness"]);
  const readiness = useQuery(dashboardNextCoursePreparationQuery(actor, job));
  if (readiness.isPending) return null;
  if (readiness.isError)
    return <ErrorState retry={() => void readiness.refetch()} />;
  const course = readiness.data;
  if (!course) return null;
  const { step } = course;
  return (
    <div className="dashboard-next-preparation">
      <h3>{t("nextPreparation")}</h3>
      {step ? (
        <p>
          {t(`readiness:requirements.${step.code}`)} ·{" "}
          {t(`readiness:${step.responsible}`)}
        </p>
      ) : (
        <p>{t("readiness:ready")}</p>
      )}
      <TextLink to={`/readiness/${course.id}`}>
        {t("readiness:detail")}
      </TextLink>
    </div>
  );
}

/** Keep one dashboard schedule and expire sessions locally when their end passes. */
export function NextAssignments({
  actor,
  next,
  totalSessions,
  zone,
}: {
  actor: string;
  next: Assignments;
  totalSessions: number;
  zone: string;
}) {
  const { t, i18n } = useTranslation("dashboard");
  const client = useQueryClient();
  const [observed, setObserved] = useState(Date.now);
  const upcoming = next
    .filter(({ ends_at }) => Date.parse(ends_at) > observed)
    .sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at));
  const hasUnseenSessions = totalSessions > next.length;
  const expireSessions = useCallback(
    (now: number) => {
      setObserved(now);
      // Older previews or a full five-row window may have more dates to fill.
      if (hasUnseenSessions)
        void client.invalidateQueries({
          queryKey: jobDashboardQuery(actor).queryKey,
        });
    },
    [actor, client, hasUnseenSessions],
  );
  useDeadlineClock(
    Math.min(...upcoming.map(({ ends_at }) => Date.parse(ends_at))),
    expireSessions,
  );
  const assignments = upcoming
    .filter(
      (entry, index) =>
        upcoming.findIndex(({ job }) => job.id === entry.job.id) === index,
    )
    .slice(0, 3);
  const feeJobs = assignments
    .filter(
      ({ job, accepted_fee }) =>
        !job.company_internal && accepted_fee === undefined,
    )
    .map(({ job }) => job.id)
    .sort();
  const fees = useQuery(dashboardAssignmentFeesQuery(actor, feeJobs));
  return (
    <section
      className="panel dashboard-assignments"
      aria-label={t("nextAssignments")}
    >
      <div className="section-heading">
        <h2>{t("nextAssignments")}</h2>
        <CalendarDays size={22} aria-hidden="true" />
      </div>
      {assignments.length ? (
        <>
          <ol className="dashboard-preview-list">
            {assignments.map(({ id, job, starts_at, accepted_fee }) => {
              // Omission is the older wire shape. An explicit null in the
              // current preview never falls back to a raw accepted snapshot.
              const claim =
                accepted_fee === undefined && fees.isSuccess
                  ? fees.data.find(({ job_id }) => job_id === job.id)
                  : accepted_fee;
              const fee =
                claim?.total_amount != null
                  ? money(claim.total_amount, claim.currency, i18n.language)
                  : "–";
              return (
                <li key={id}>
                  <div>
                    <Link to={`/jobs/${job.id}`}>{job.title}</Link>
                    <small>{dateTime(starts_at, i18n.language, zone)}</small>
                  </div>
                  {job.company_internal && !accepted_fee ? (
                    <p className="dashboard-assignment-fee muted">
                      {t("internalAssignmentBilling")}
                    </p>
                  ) : accepted_fee !== undefined || !fees.isPending ? (
                    <dl className="dashboard-assignment-fee">
                      <dt>{t("assignmentFee")}</dt>
                      <dd>
                        {fee === "–" ? t("assignmentFeeUnavailable") : fee}
                      </dd>
                    </dl>
                  ) : null}
                </li>
              );
            })}
          </ol>
          <NextPreparation
            key={assignments[0].job.id}
            actor={actor}
            job={assignments[0].job.id}
          />
        </>
      ) : (
        <p className="muted">
          {t(
            hasUnseenSessions
              ? "moreConfirmedAssignments"
              : "noConfirmedAssignments",
          )}
        </p>
      )}
      <TextLink to="/calendar">{t("openCalendar")}</TextLink>
    </section>
  );
}
