import { useMemo, useState } from "react";
import { DateTime } from "luxon";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { ErrorState, Field, Loading } from "../../components/common";
import { Button } from "../../components/ui/button";
import { dateTime, money } from "../../lib/dates";
import {
  compareCourseSchedules,
  scheduledCourseSummary,
} from "../learning/course-phase";
import { forecastPeriod } from "../analytics/period";
import { runsQuery } from "../operations/data";
import { groupedEarnings } from "./api";
import { commissionAccessQuery } from "./commission-api";
import { FinanceRows } from "./finance-rows";
import { InternalCoursePriceImport } from "./internal-course-prices";
import type { EarningRecord } from "./types";
import "./i18n";

type Period = "all" | "90" | "currentYear" | "nextYear";

export function PersonalConfirmedWork({
  actor,
  zone,
  earnings,
}: {
  actor: string;
  zone: string;
  earnings: UseQueryResult<EarningRecord[]>;
}) {
  const { t, i18n } = useTranslation("commercial");
  const [period, setPeriod] = useState<Period>("all");
  const today = DateTime.now().setZone(zone);
  const bounds =
    period === "all"
      ? null
      : period === "90"
        ? forecastPeriod("90", today.year, today)
        : forecastPeriod(
            "year",
            today.year + (period === "nextYear" ? 1 : 0),
            today,
          );
  const { from, until } = bounds ?? {};
  const courses = useQuery(
    runsQuery(actor, false, false, true, undefined, undefined, true),
  );
  const internal = useMemo(
    () =>
      courses.isSuccess
        ? courses.data.flatMap((run) =>
            (run.jobs ?? [])
              .filter(
                (job) =>
                  job.company_internal &&
                  job.own_claim?.some(
                    ({ lecturer_id }) => lecturer_id === actor,
                  ),
              )
              .map((job) => ({ job, run })),
          )
        : [],
    [actor, courses.data, courses.isSuccess],
  );
  const prices = useQuery({
    ...commissionAccessQuery(actor),
    enabled: internal.length > 0,
  });
  const result = useMemo(() => {
    const now = courses.dataUpdatedAt;
    const matchesDate = (startsAt: string | null | undefined) => {
      if (period === "all") return true;
      if (!startsAt || !from || !until) return false;
      const date = DateTime.fromISO(startsAt, { zone }).toISODate();
      return date !== null && date >= from && date < until;
    };
    const accepted = (earnings.isSuccess ? earnings.data : []).filter(
      (row) =>
        row.lecturer_id === actor &&
        row.invoice_review_reason !== "cancelled" &&
        matchesDate(row.starts_at),
    );
    return {
      fees: groupedEarnings(accepted),
      count: new Set(accepted.map(({ job_id }) => job_id)).size,
      matchingInternal: internal
        .map((row) => ({
          ...row,
          schedule: scheduledCourseSummary(row.run.course_sessions, now),
        }))
        .filter(({ schedule }) => matchesDate(schedule.first?.iso))
        .sort((a, b) => compareCourseSchedules(a.schedule, b.schedule)),
    };
  }, [
    actor,
    courses.dataUpdatedAt,
    earnings.data,
    earnings.isSuccess,
    from,
    internal,
    period,
    until,
    zone,
  ]);

  return (
    <section
      className="panel commercial-section commercial-currency"
      aria-label={t("personalConfirmedWork")}
    >
      <div className="commercial-section-heading">
        <h2>{t("personalConfirmedWork")}</h2>
        <Field id="personal-fee-period" label={t("personalFeePeriod")}>
          <select
            id="personal-fee-period"
            value={period}
            onChange={(event) => {
              const next = event.target.value;
              if (
                next === "all" ||
                next === "90" ||
                next === "currentYear" ||
                next === "nextYear"
              )
                setPeriod(next);
            }}
          >
            <option value="all">{t("personalFeePeriodAll")}</option>
            <option value="90">{t("personalFeePeriod90")}</option>
            <option value="currentYear">
              {t("personalFeeCalendarYear", { year: today.year })}
            </option>
            <option value="nextYear">
              {t("personalFeeCalendarYear", { year: today.year + 1 })}
            </option>
          </select>
        </Field>
      </div>
      <p className="muted commercial-small">
        {t("personalConfirmedWorkBasis")}
      </p>
      {earnings.isPending && <Loading />}
      {earnings.isError && (
        <p className="muted">{t("personalFeeUnavailable")}</p>
      )}
      <dl>
        {earnings.isSuccess && (
          <div>
            <dt>{t("personalConfirmedBillableCount")}</dt>
            <dd>{result.count}</dd>
          </div>
        )}
        {courses.isSuccess && (
          <div>
            <dt>{t("internalFinanceAssignments")}</dt>
            <dd>
              {new Set(result.matchingInternal.map(({ run }) => run.id)).size}
            </dd>
          </div>
        )}
        {result.fees.map((fee) => (
          <div key={fee.currency}>
            <dt>{t("personalConfirmedFee", { currency: fee.currency })}</dt>
            <dd>
              {money(
                fee.expected +
                  fee.review +
                  fee.completed +
                  fee.invoiced +
                  fee.paid,
                fee.currency,
                i18n.language,
              )}
            </dd>
          </div>
        ))}
      </dl>
      {courses.isError && <ErrorState retry={() => void courses.refetch()} />}
      {result.matchingInternal.length > 0 &&
        prices.isSuccess &&
        prices.data.can_manage_gross && (
          <InternalCoursePriceImport
            actor={actor}
            rows={result.matchingInternal}
          />
        )}
      {result.matchingInternal.length > 0 && (
        <section className="personal-internal-work">
          <h3>{t("personalInternalWorkDetails")}</h3>
          <p className="muted">{t("internalFinanceAssignmentsHint")}</p>
          <FinanceRows
            label={t("internalFinanceAssignments")}
            total={result.matchingInternal.length}
          >
            {(shown) => (
              <ul className="session-list">
                {result.matchingInternal.slice(0, shown).map(({ job, run }) => (
                  <li key={job.id}>
                    <strong>{job.title}</strong>
                    <Button asChild size="sm" variant="secondary">
                      <Link to={`/jobs/${encodeURIComponent(job.id)}`}>
                        {t("openFinanceAssignment")}
                      </Link>
                    </Button>
                    {run.course_sessions.length > 0 && (
                      <div className="personal-internal-work-dates">
                        <strong>
                          {t("financeCourseDates")} · {run.time_zone}
                        </strong>
                        <ul>
                          {run.course_sessions.map(
                            ({ id, starts_at, ends_at }) => (
                              <li key={id}>
                                <time dateTime={starts_at}>
                                  {dateTime(
                                    starts_at,
                                    i18n.language,
                                    run.time_zone,
                                  )}
                                </time>
                                <span aria-hidden="true">–</span>
                                <time dateTime={ends_at}>
                                  {dateTime(
                                    ends_at,
                                    i18n.language,
                                    run.time_zone,
                                  )}
                                </time>
                              </li>
                            ),
                          )}
                        </ul>
                      </div>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </FinanceRows>
        </section>
      )}
    </section>
  );
}
