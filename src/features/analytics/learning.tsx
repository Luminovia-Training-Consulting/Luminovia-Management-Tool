/** Course participation, attendance and assessment reporting for authorized portal actors. */
import { portalInternalEdition } from "../../lib/installation-brand";
import type { FinanceScope } from "../../app/finance-access";
import { useState, type FormEvent, type ReactNode } from "react";
import { hashKey, useQuery, useQueryClient } from "@tanstack/react-query";
import { DateTime } from "luxon";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../../components/ui/button";
import {
  ErrorState,
  Field,
  Loading,
  Notice,
  PageHeading,
} from "../../components/common";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { PageNotFound } from "../../components/page-not-found";
import { useOnline } from "../../lib/online";
import { useAuth } from "../auth/auth-context";
import { companyLmsMemberContextQuery } from "../operations/company-lms-member-context";
import {
  analyticsPreset,
  reportDateLabel,
  type AnalyticsPeriod,
  type AnalyticsPreset,
} from "./period";
import { analyticsScopes, type AnalyticsScope } from "./schema";
import {
  hasLearningAnalytics,
  learningAnalyticsAccessQuery,
  learningAnalyticsReportQuery,
} from "./learning-api";
import {
  learningAssessmentFields,
  learningReportStatus,
  type LearningAnalyticsAccess,
  type LearningAnalyticsReport,
  type LearningReportStatus,
} from "./learning-schema";
import {
  BarChart,
  ChartKey,
  ChartTable,
  LineChart,
  TimeDonut,
  type ChartSeries,
} from "./charts";
import { LearningExportControls } from "./learning-export-controls";
import { PeriodForm, Totals } from "./report-ui";
import { ResultFilter } from "../../components/result-filter";
import "./learning-i18n";

const presets = ["around", "historyYear", "nextQuarter"] as const;
const coursesPerPage = 25;

function learningReportPages(total: number) {
  return Math.max(1, Math.ceil(total / coursesPerPage));
}

function courseWorkspace(id: string) {
  return `/courses/${id}/workspace`;
}

/** Assessment rows are already thresholded by the authorized server projection. */
function LearningAssessment({ report }: { report: LearningAnalyticsReport }) {
  const { t, i18n } = useTranslation("learningAnalytics");
  const assessment = report.assessment;
  if (!assessment?.courses.length) return null;
  const number = new Intl.NumberFormat(i18n.language, {
    maximumFractionDigits: 2,
  });
  const assessmentsByCourse = new Map(
    assessment.courses.map((entry) => [entry.course_id, entry]),
  );
  return (
    <section className="panel">
      <h2>{t("assessment")}</h2>
      <p className="analytics-muted">
        {t("assessmentPage")}{" "}
        {t("assessmentBasis", {
          version: assessment.metric_version,
          minimum: assessment.minimum_learner_count,
        })}
      </p>
      <div
        className="analytics-scroll analytics-data"
        role="region"
        tabIndex={0}
        aria-label={t("assessment")}
      >
        <table>
          <thead>
            <tr>
              <th scope="col">{t("course")}</th>
              {learningAssessmentFields.map((field) => (
                <th scope="col" key={field}>
                  {t(field)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {report.courses.map((course) => {
              const values = assessmentsByCourse.get(course.id);
              if (!values) return null;
              return (
                <tr key={course.id}>
                  <th scope="row">
                    {course.status === "archived" ? (
                      course.title
                    ) : (
                      <Link
                        to={`${courseWorkspace(course.id)}#course-gradebook`}
                        aria-label={t("courseGradebook", {
                          course: course.title,
                        })}
                      >
                        {course.title}
                      </Link>
                    )}
                  </th>
                  {learningAssessmentFields.map((field) => {
                    const value = values[field];
                    return (
                      <td key={field}>
                        {value === null ? "—" : number.format(value)}
                      </td>
                    );
                  })}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function LearningReport({
  report,
  scope,
  page,
  setPage,
  exports,
}: {
  report: LearningAnalyticsReport;
  scope: AnalyticsScope;
  page: number;
  setPage: (page: number) => void;
  exports: ReactNode;
}) {
  const { t, i18n } = useTranslation("learningAnalytics");
  const number = new Intl.NumberFormat(i18n.language, {
    maximumFractionDigits: 0,
  });
  const percent = new Intl.NumberFormat(i18n.language, {
    style: "percent",
    maximumFractionDigits: 0,
  });
  const hours = new Intl.NumberFormat(i18n.language, {
    style: "unit",
    unit: "hour",
    maximumFractionDigits: 1,
  });
  const labels = report.months.map(({ month }) =>
    DateTime.fromISO(month, { zone: "UTC" })
      .setLocale(i18n.language)
      .toLocaleString({ month: "short", year: "2-digit" }),
  );
  const { totals, courses } = report;
  const pages = learningReportPages(totals.courses);
  const showCourseStatistics = portalInternalEdition && scope !== "personal";
  const counts: ChartSeries[] = [
    {
      name: t("finished"),
      values: report.months.map((month) => month.finished),
      tone: "past",
    },
    {
      name: t("upcoming"),
      values: report.months.map((month) => month.upcoming),
      tone: "future",
    },
  ];
  const participation: ChartSeries[] = [
    {
      name: t("enrolments"),
      values: report.months.map((month) => month.enrolments),
      tone: "past",
    },
    {
      name: t("completions"),
      values: report.months.map((month) => month.completions),
      tone: "open",
    },
  ];
  const rate = (count: number, total: number) =>
    total === 0 ? "—" : percent.format(count / total);
  const readings = [
    "courses",
    "upcoming",
    "participants",
    "enrolments",
    "completions",
    "certificates",
    "sessions",
  ] as const;
  const showCourseTrend = report.months.some(
    ({ finished, upcoming }) => finished > 0 || upcoming > 0,
  );

  if (!totals.courses) return <p className="panel">{t("empty")}</p>;
  return (
    <>
      <section>
        <h2>{t("selectionTotals")}</h2>
        <Totals
          items={[
            ...readings.map((key) => ({
              label: t(key === "upcoming" ? "upcomingCourses" : key),
              value: number.format(totals[key]),
            })),
            { label: t("minutes"), value: hours.format(totals.minutes / 60) },
            {
              label: t("completionRate"),
              value: rate(totals.completions, totals.enrolments),
            },
            {
              label: t("attendanceRate"),
              value: rate(totals.present, totals.present + totals.absent),
            },
          ]}
        />
      </section>
      <section className="panel">
        <div className="analytics-section-heading">
          <div>
            <h2>{t("courseBreakdown")}</h2>
            <p className="analytics-muted">
              {t("coursePageResults", {
                shown: number.format(courses.length),
                total: number.format(totals.courses),
              })}
            </p>
          </div>
          {courses.length > 0 && exports}
        </div>
        {pages > 1 && (
          <div className="page-actions learning-course-page-navigation">
            <Button
              variant="secondary"
              disabled={page === 1}
              onClick={() => setPage(page - 1)}
            >
              {t("previous")}
            </Button>
            <span role="status">{t("page", { page, pages })}</span>
            <Button
              variant="secondary"
              disabled={page >= pages}
              onClick={() => setPage(page + 1)}
            >
              {t("next")}
            </Button>
          </div>
        )}
        <div
          className="analytics-scroll analytics-data"
          role="region"
          aria-label={t("courseBreakdown")}
          tabIndex={0}
        >
          <table>
            <thead>
              <tr>
                {[
                  "course",
                  "status",
                  "courseStart",
                  "enrolments",
                  "completions",
                  "certificates",
                  "sessions",
                  "minutes",
                  "attendanceRate",
                ].map((key) => (
                  <th scope="col" key={key}>
                    {t(key)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {courses.map((course) => (
                <tr key={course.id}>
                  <th scope="row">
                    {course.status === "archived" ? (
                      course.title
                    ) : (
                      <Link to={courseWorkspace(course.id)}>
                        {course.title}
                      </Link>
                    )}
                    <div className="analytics-muted">
                      {course.organisation}
                      {course.class_name ? ` · ${course.class_name}` : ""}
                    </div>
                    {showCourseStatistics && course.status !== "archived" && (
                      <Link
                        className="text-link"
                        to={`${courseWorkspace(course.id)}#course-statistics`}
                        aria-label={t("courseStatisticsFor", {
                          course: course.title,
                        })}
                      >
                        {t("courseStatistics")}
                      </Link>
                    )}
                  </th>
                  <td>{t(course.status)}</td>
                  <td>
                    {course.starts_at
                      ? DateTime.fromISO(course.starts_at)
                          .setZone(report.time_zone)
                          .setLocale(i18n.language)
                          .toLocaleString(DateTime.DATE_MED)
                      : "—"}
                  </td>
                  <td>{number.format(course.enrolments)}</td>
                  <td>{number.format(course.completions)}</td>
                  <td>{number.format(course.certificates)}</td>
                  <td>{number.format(course.sessions)}</td>
                  <td>{hours.format(course.minutes / 60)}</td>
                  <td>
                    {rate(course.present, course.present + course.absent)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
      <LearningAssessment report={report} />
      {showCourseTrend && (
        <section className="panel">
          <h2>{t("coursesOverTime")}</h2>
          <ChartKey series={counts} />
          <BarChart labels={labels} series={counts} format={number.format} />
          <ChartTable
            title={t("data")}
            month={t("month")}
            labels={labels}
            series={counts}
            format={number.format}
          />
        </section>
      )}
      <section className="panel">
        <h2>{t("participantsOverTime")}</h2>
        <ChartKey series={participation} />
        <LineChart
          labels={labels}
          series={participation}
          format={number.format}
        />
        <ChartTable
          title={t("data")}
          month={t("month")}
          labels={labels}
          series={participation}
          format={number.format}
        />
      </section>
      <section className="panel">
        <h2>{t("attendance")}</h2>
        <TimeDonut
          past={totals.present}
          future={totals.absent}
          pastLabel={t("present")}
          futureLabel={t("absent")}
          empty={t("attendanceEmpty")}
          format={number.format}
          percent={percent.format}
        />
        <p>
          {t("excused")} · {number.format(totals.excused)}
        </p>
        <p className="analytics-muted">{t("attendanceBasis")}</p>
      </section>
    </>
  );
}

function LearningAnalyticsView({
  actor,
  access,
  fixedScope,
}: {
  actor: string;
  access: LearningAnalyticsAccess;
  fixedScope?: FinanceScope;
}) {
  const { t, i18n } = useTranslation("learningAnalytics");
  const cache = useQueryClient();
  const [selectedScope, setScope] = useState<AnalyticsScope>();
  const [organisationId, setOrganisation] = useState("");
  const [preset, setPreset] = useState<AnalyticsPreset>("around");
  const [periodOverride, setPeriod] = useState<AnalyticsPeriod>();
  const [status, setStatus] = useState<LearningReportStatus>("all");
  const [search, setSearch] = useState("");
  const [searchDraft, setSearchDraft] = useState("");
  const [dateFormVersion, resetDateForm] = useState(0);
  const [page, setPage] = useState(1);

  const companies = access.organisations.filter(({ company }) => company);
  const resolveMemberContext =
    portalInternalEdition &&
    !access.staff &&
    (fixedScope === "company" ||
      (fixedScope === undefined && companies.length > 0));
  const memberContext = useQuery({
    ...companyLmsMemberContextQuery(actor),
    enabled: resolveMemberContext,
  });
  const currentMember =
    memberContext.isSuccess && memberContext.isFetchedAfterMount
      ? memberContext.data
      : undefined;
  const memberCompanyId =
    currentMember?.state === "company" ? currentMember.company.id : undefined;
  const ownCompany = resolveMemberContext
    ? companies.find(({ id }) => id === memberCompanyId)
    : companies.length === 1
      ? companies[0]
      : undefined;
  const companyScopeAvailable = access.staff
    ? companies.length > 0
    : Boolean(ownCompany);
  const scopes = analyticsScopes.filter(
    (scope) =>
      (!fixedScope || scope === fixedScope) &&
      (scope === "company" ? companyScopeAvailable : access[scope]),
  );
  const scope =
    selectedScope && scopes.includes(selectedScope)
      ? selectedScope
      : scopes.includes("staff")
        ? "staff"
        : scopes[0];
  const organisations = scope === "company" ? companies : access.organisations;
  const organisation =
    scope === "company" && !access.staff
      ? ownCompany
      : (organisations.find(({ id }) => id === organisationId) ??
        (scope === "company" ? companies[0] : undefined));
  const zone = access.time_zone ?? "UTC";
  const period =
    periodOverride ?? analyticsPreset(preset, DateTime.now().setZone(zone));
  const reportQuery = learningAnalyticsReportQuery(actor, {
    scope: scope ?? "personal",
    organisation: scope === "personal" ? null : (organisation?.id ?? null),
    period,
    status,
    search,
    page,
  });
  const query = useQuery({ ...reportQuery, enabled: Boolean(scope) });
  const lastPage = query.isSuccess
    ? learningReportPages(query.data.totals.courses)
    : page;
  if (page > lastPage) {
    setPage(lastPage);
    return <Loading />;
  }
  if (!scope) {
    if (resolveMemberContext && memberContext.isError)
      return <ErrorState retry={() => void memberContext.refetch()} />;
    if (resolveMemberContext && !currentMember) return <Loading />;
    const companyScopeAmbiguous = resolveMemberContext
      ? currentMember?.state === "ambiguous"
      : companies.length > 1;
    return (
      <p className="panel">
        {t(
          !access.staff && companyScopeAmbiguous && fixedScope !== "personal"
            ? "companyScopeAmbiguous"
            : "unavailable",
        )}
      </p>
    );
  }
  const reportScope =
    scope === "personal"
      ? t("personal")
      : (organisation?.name ?? t("allOrganisations"));
  const reportContext = [
    reportDateLabel(period, i18n.language),
    status === "all" ? "" : t(status),
    search ? t("appliedSearch", { search }) : "",
  ]
    .filter(Boolean)
    .join(" · ");

  function searchCourses(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSearch(searchDraft.trim());
    setPage(1);
  }

  function resetFilters() {
    setOrganisation("");
    setPreset("around");
    setPeriod(undefined);
    setStatus("all");
    setSearch("");
    setSearchDraft("");
    setPage(1);
    resetDateForm((version) => version + 1);
  }

  return (
    <>
      <div className="result-tools">
        <p className="result-filter-context">
          <strong>{reportScope}</strong>
          {` · ${reportContext}`}
        </p>
        <ResultFilter
          label={t("reportFilters")}
          activeCount={
            Number(scope === "staff" && Boolean(organisation)) +
            Number(Boolean(periodOverride) || preset !== "around") +
            Number(status !== "all") +
            Number(Boolean(search))
          }
        >
          <div className="analytics-filters">
            {scopes.length > 1 && (
              <Field id="learning-scope" label={t("scope")}>
                <select
                  value={scope}
                  onChange={(event) => {
                    setScope(event.target.value as AnalyticsScope);
                    setOrganisation("");
                    setPage(1);
                  }}
                >
                  {scopes.map((value) => (
                    <option key={value} value={value}>
                      {t(value)}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            {access.staff &&
              scope !== "personal" &&
              organisations.length > 0 && (
                <Field id="learning-company" label={t("organisation")}>
                  <select
                    value={organisation?.id ?? ""}
                    onChange={(event) => {
                      setOrganisation(event.target.value);
                      setPage(1);
                    }}
                  >
                    {scope === "staff" && (
                      <option value="">{t("allOrganisations")}</option>
                    )}
                    {organisations.map(({ id, name }) => (
                      <option key={id} value={id}>
                        {name}
                      </option>
                    ))}
                  </select>
                </Field>
              )}
            <Field id="learning-period" label={t("period")}>
              <select
                value={periodOverride ? "custom" : preset}
                onChange={(event) => {
                  setPreset(event.target.value as AnalyticsPreset);
                  setPeriod(undefined);
                  setPage(1);
                }}
              >
                {periodOverride && (
                  <option value="custom">{t("custom")}</option>
                )}
                {presets.map((value) => (
                  <option key={value} value={value}>
                    {t(value)}
                  </option>
                ))}
              </select>
            </Field>
            <Field id="learning-status" label={t("status")}>
              <select
                value={status}
                onChange={(event) => {
                  setStatus(learningReportStatus.parse(event.target.value));
                  setPage(1);
                }}
              >
                {learningReportStatus.options.map((value) => (
                  <option key={value} value={value}>
                    {t(value)}
                  </option>
                ))}
              </select>
            </Field>
          </div>
          <PeriodForm
            idPrefix="learning-dates"
            key={`${period.from}/${period.through}/${dateFormVersion}`}
            period={period}
            onApply={(next) => {
              setPeriod(next);
              setPage(1);
            }}
          />
          <form
            className="analytics-filters analytics-date-filters"
            onSubmit={searchCourses}
          >
            <Field id="learning-search" label={t("search")}>
              <input
                type="search"
                name="search"
                maxLength={120}
                value={searchDraft}
                onChange={(event) => setSearchDraft(event.target.value)}
              />
            </Field>
            <Button type="submit" variant="secondary">
              {t("applySearch")}
            </Button>
          </form>
          <div className="analytics-filter-footer">
            <p className="analytics-muted">{t("zone", { zone })}</p>
            <Button type="button" variant="ghost" onClick={resetFilters}>
              {t("resetFilters")}
            </Button>
          </div>
        </ResultFilter>
      </div>
      <p className="analytics-muted">{t("cohortBasis")}</p>
      {query.isPending ? (
        <Loading />
      ) : query.isError ? (
        <ErrorState retry={() => void query.refetch()} />
      ) : (
        <LearningReport
          report={query.data}
          scope={scope}
          page={page}
          setPage={setPage}
          exports={
            <LearningExportControls
              key={hashKey(reportQuery.queryKey)}
              actor={actor}
              page={page}
              period={period}
              context={`${reportScope} · ${reportContext}`}
              refresh={() => cache.fetchQuery({ ...reportQuery, staleTime: 0 })}
            />
          }
        />
      )}
    </>
  );
}

export function LearningAnalyticsPage({
  scope,
}: { scope?: FinanceScope } = {}) {
  const { t } = useTranslation("learningAnalytics");
  const actor = useAuth().session?.user.id ?? "";
  const online = useOnline();
  const lmsAvailable = useInternalLmsAvailability() !== false;
  const access = useQuery({
    ...learningAnalyticsAccessQuery(actor),
    enabled: Boolean(actor && online && lmsAvailable),
    refetchOnMount: "always",
  });
  if (!lmsAvailable) return <PageNotFound />;
  return (
    <div className="portal-analytics">
      <PageHeading title={t("title")} description={t("description")} />
      {!online ? (
        <Notice>{t("offline")}</Notice>
      ) : access.isError ? (
        <ErrorState retry={() => void access.refetch()} />
      ) : access.isPending || !access.isFetchedAfterMount ? (
        <Loading />
      ) : hasLearningAnalytics(access.data) ||
        (portalInternalEdition && scope === "company") ? (
        <LearningAnalyticsView
          actor={actor}
          access={access.data}
          fixedScope={scope}
        />
      ) : (
        <p className="panel">{t("unavailable")}</p>
      )}
    </div>
  );
}
