/**
 * Role-adapted dashboard with server-aggregated job counts, bounded matching
 * suggestions and personal widgets. Preview-array length never replaces totals;
 * current roles/capabilities gate the actor-scoped queries.
 */
import { FinancialSummaryCards } from "../commercial/financial-summary-cards";
import { Link } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ArrowUpRight,
  BriefcaseBusiness,
  CalendarDays,
  GraduationCap,
  MapPin,
} from "lucide-react";
import { useAuth } from "../auth/auth-context";
import { useAcademyBrand } from "../branding/academy-branding";
import {
  hasJobStaffRole,
  hasTeachingRole,
} from "../auth/internal-capabilities";
import { profileQuery, userRolesQuery } from "../../lib/queries";
import { JobCard } from "../jobs/card";
import { jobDashboardQuery } from "../jobs/discovery-api";
import {
  hasConfirmedAssignment,
  isCourseOfferOpen,
} from "../operations/course-offer-status";
import { runsQuery, type CourseRun } from "../operations/data";
import { ErrorState, Loading, Notice, TextLink } from "../../components/common";
import { dateTime, validZone } from "../../lib/dates";
import { DashboardShortcuts, DashboardWidgets } from "./widgets";
import { NextAssignments } from "./next-assignments";
import { DashboardMonthForecast, PaidThisMonth } from "./monthly-outlook";
import { useDashboardMonth } from "./dashboard-month";
import { notificationPreviewQuery } from "../notifications/api";
import "../jobs/removal-appeals-i18n";
import "./i18n";
import "./dashboard.css";

interface CompanyDashboardOffer {
  id: string;
  title: string;
  status: string;
  delivery_type: string;
  customer_name?: string | null;
  location?: string | null;
  time_zone: string;
  open_positions: number;
  job_sessions: ReadonlyArray<{ id: string; starts_at: string }>;
}

interface CompanyUpcomingSession {
  id: string;
  starts_at: string;
  ends_at: string;
  job: { id: string; title: string };
}

function summarizeCompanyDashboard(
  runs: readonly CourseRun[],
  now = Date.now(),
) {
  const activeRuns = runs.filter((run) => !run.archived_at);
  let activeCoursesCount = 0;
  let drafts = 0;
  let expired = 0;
  let upcoming = 0;
  const openOffers: Array<CompanyDashboardOffer & { earliestMs: number }> = [];
  const upcomingSessions: CompanyUpcomingSession[] = [];

  for (const run of activeRuns) {
    const jobs = run.jobs ?? [];
    const sessions = run.course_sessions ?? [];
    const runTitle = jobs[0]?.title || run.course_template_summary?.title || "";
    const isPublishedRun =
      run.published ||
      jobs.some(
        (job) =>
          job.status === "published" ||
          job.status === "filled" ||
          (job.status !== "draft" && hasConfirmedAssignment(job)),
      );
    if (isPublishedRun) activeCoursesCount += 1;
    if (jobs.length === 0 && !run.published) drafts += 1;

    for (const job of jobs) {
      if (job.status === "draft") drafts += 1;
      const offerSessions = sessions.length
        ? sessions
        : (job.first_session ?? []).map((s, idx) => ({
            id: `${job.id}-s-${idx}`,
            starts_at: s.starts_at,
          }));
      const earliestMs = offerSessions.reduce(
        (min, s) => Math.min(min, Date.parse(s.starts_at)),
        Number.POSITIVE_INFINITY,
      );
      if (isCourseOfferOpen(job, now)) {
        const confirmed =
          job.job_claims?.filter(({ status }) => status === "confirmed")
            .length ?? 0;
        const open_positions = Math.max(1, (job.capacity ?? 1) - confirmed);
        openOffers.push({
          id: job.id,
          title: job.title || runTitle,
          status: job.status,
          delivery_type: run.delivery_type,
          customer_name: run.organisations?.name ?? null,
          location: run.venue || null,
          time_zone: run.time_zone,
          open_positions,
          job_sessions: offerSessions,
          earliestMs,
        });
        if (earliestMs >= now && earliestMs < now + 14 * 86_400_000)
          upcoming += 1;
      } else if (job.status === "published" && !hasConfirmedAssignment(job)) {
        if (
          (job.claim_deadline && Date.parse(job.claim_deadline) <= now) ||
          (Number.isFinite(earliestMs) && earliestMs <= now)
        )
          expired += 1;
      }
    }

    for (const session of sessions) {
      if (Date.parse(session.ends_at) > now) {
        upcomingSessions.push({
          id: session.id,
          starts_at: session.starts_at,
          ends_at: session.ends_at,
          job: { id: jobs[0]?.id ?? run.id, title: runTitle },
        });
      }
    }
  }

  openOffers.sort(
    (a, b) => a.earliestMs - b.earliestMs || a.id.localeCompare(b.id),
  );
  upcomingSessions.sort(
    (a, b) =>
      Date.parse(a.starts_at) - Date.parse(b.starts_at) ||
      a.id.localeCompare(b.id),
  );

  return {
    open_count: openOffers.length,
    assignment_count: activeCoursesCount,
    next_session_count: upcomingSessions.length,
    suggestions: openOffers.slice(0, 2),
    next_assignments: upcomingSessions.slice(0, 5),
    management: { drafts, expired, upcoming },
  };
}

function CompanyUpcomingRuns({
  next,
  zone,
  language,
}: {
  next: ReadonlyArray<{
    id: string;
    starts_at: string;
    job: { id: string; title: string };
  }>;
  zone: string;
  language: string;
}) {
  const { t } = useTranslation("dashboard");
  const runs = next
    .filter(
      (entry, index) =>
        next.findIndex(({ job }) => job.id === entry.job.id) === index,
    )
    .slice(0, 3);
  return (
    <section
      className="panel dashboard-assignments"
      aria-label={t("companyUpcomingRuns")}
    >
      <div className="section-heading">
        <h2>{t("companyUpcomingRuns")}</h2>
        <CalendarDays size={22} aria-hidden="true" />
      </div>
      {runs.length ? (
        <ol className="dashboard-preview-list">
          {runs.map(({ id, job, starts_at }) => (
            <li key={id}>
              <div>
                <Link to="/courses">{job.title}</Link>
                <small>{dateTime(starts_at, language, zone)}</small>
              </div>
            </li>
          ))}
        </ol>
      ) : (
        <p className="muted">{t("noCompanyUpcomingRuns")}</p>
      )}
      <div className="dashboard-destination-actions">
        <TextLink to="/calendar">{t("openCalendar")}</TextLink>
        <TextLink to="/courses">{t("courses")}</TextLink>
      </div>
    </section>
  );
}

function CompanyOfferCard({
  job,
  index,
  language,
}: {
  job: CompanyDashboardOffer;
  index: number;
  language: string;
}) {
  const { t } = useTranslation();
  const dashboard = useTranslation("dashboard").t;
  const first = job.job_sessions.reduce<string | null>(
    (earliest, session) =>
      !earliest || Date.parse(session.starts_at) < Date.parse(earliest)
        ? session.starts_at
        : earliest,
    null,
  );
  return (
    <article className={`job-card accent-${index % 4}`}>
      <div className="job-card-top">
        <span className="badge">{t(job.delivery_type)}</span>
        <span className={`status status-${job.status}`}>{t(job.status)}</span>
      </div>
      {job.customer_name && <p className="job-customer">{job.customer_name}</p>}
      <h2>
        <Link to="/courses">
          {job.title}
          <ArrowUpRight size={21} aria-hidden="true" />
        </Link>
      </h2>
      <ul className="job-card-meta">
        {job.location && (
          <li>
            <MapPin size={15} aria-hidden="true" />
            <span>{job.location}</span>
          </li>
        )}
        {first && (
          <li>
            <CalendarDays size={15} aria-hidden="true" />
            <span>{dateTime(first, language, job.time_zone)}</span>
          </li>
        )}
      </ul>
      <div className="job-card-foot">
        <span className="muted">
          {dashboard("companyOpenPositions", { count: job.open_positions })} ·{" "}
          {dashboard("companySessionsCount", {
            count: job.job_sessions.length,
          })}
        </span>
      </div>
    </article>
  );
}

/** Compose personal entry points, actual offers and confirmed assignments from shared queries. */
export function Dashboard() {
  const { t, i18n } = useTranslation();
  const brand = useAcademyBrand();
  const dashboard = useTranslation("dashboard").t;
  const inbox = useTranslation("inbox").t;
  const appeals = useTranslation("removalAppeals").t;
  const { session } = useAuth();
  const profile = useQuery(profileQuery(session!.user.id));
  const roles = useQuery({
    ...userRolesQuery(session!.user.id),
    // Shell polls this shared key and resets private data when authorization changes.
    refetchInterval: false,
  });
  const staff = hasJobStaffRole(roles.data);
  const teaching = hasTeachingRole(roles.data);
  const clientAccount = Boolean(roles.data?.includes("client"));
  const companyOnly = !staff && clientAccount;
  const zone =
    profile.data?.time_zone && validZone(profile.data.time_zone)
      ? profile.data.time_zone
      : "Europe/Berlin";
  const canShowPersonalFinance =
    roles.isSuccess && teaching && profile.isSuccess;
  const monthOverview = useDashboardMonth(
    session!.user.id,
    zone,
    canShowPersonalFinance,
  );
  const jobs = useQuery({
    ...jobDashboardQuery(session!.user.id),
    enabled: roles.isSuccess && staff,
  });
  const companyRuns = useQuery({
    ...runsQuery(session!.user.id, false, true, false),
    enabled: roles.isSuccess && companyOnly,
  });
  const notifications = useQuery({
    ...notificationPreviewQuery(session!.user.id),
    enabled: roles.isSuccess && teaching,
    // The header owns polling for this actor's shared preview.
    refetchInterval: false,
  });
  const removals = notifications.isSuccess
    ? notifications.data.items.filter(
        (item) =>
          item.kind === "claim_cancelled" &&
          item.assignment_removed &&
          !item.read_at,
      )
    : [];
  if (roles.isPending) return <Loading />;
  if (roles.isError) return <ErrorState retry={() => void roles.refetch()} />;
  // Keep independent widgets usable while the authorized summary loads.
  const jobSummary = staff && jobs.isSuccess ? jobs.data : undefined;
  const companySummary =
    companyOnly && companyRuns.isSuccess
      ? summarizeCompanyDashboard(companyRuns.data)
      : undefined;
  const suggested = jobSummary?.suggestions ?? [];
  const companySuggestions = companySummary?.suggestions ?? [];
  const matching = teaching && jobSummary?.matching;
  const next = jobSummary?.next_assignments ?? [];
  const offersPending = staff ? jobs.isPending : companyRuns.isPending;
  const offersError = staff ? jobs.isError : companyRuns.isError;
  const retryOffers = staff
    ? () => void jobs.refetch()
    : () => void companyRuns.refetch();
  const hasOffers = staff
    ? suggested.length > 0
    : companySuggestions.length > 0;
  const metrics = staff
    ? [
        {
          label: t("openJobs"),
          number: jobSummary?.open_count,
          icon: BriefcaseBusiness,
          color: "mint",
          to: "/jobs",
        },
        ...(teaching
          ? [
              {
                label: t("myAssignments"),
                number: jobSummary?.assignment_count,
                icon: GraduationCap,
                color: "peach",
                to: "/calendar",
              },
              {
                label: t("nextSessions"),
                number: jobSummary?.next_session_count,
                icon: CalendarDays,
                color: "amber",
                to: "/calendar",
              },
            ]
          : []),
      ]
    : clientAccount
      ? [
          {
            label: dashboard("companyOpenCourses"),
            number: companySummary?.open_count,
            icon: BriefcaseBusiness,
            color: "mint",
            to: "/courses",
          },
          {
            label: dashboard("companyActiveCourses"),
            number: companySummary?.assignment_count,
            icon: GraduationCap,
            color: "peach",
            to: "/courses",
          },
          {
            label: t("nextSessions"),
            number: companySummary?.next_session_count,
            icon: CalendarDays,
            color: "amber",
            to: "/calendar",
          },
        ]
      : [];
  const offersTitle = staff
    ? matching
      ? dashboard("matches")
      : t("openJobs")
    : dashboard("companyOpenOffers");
  return (
    <section className="dashboard-page" aria-label={t("workspace")}>
      <header className="dashboard-welcome section-banner" data-tone="violet">
        <div className="dashboard-welcome-copy">
          <h1>
            {t("greeting", {
              name: profile.data?.display_name.split(" ")[0] || brand.shortName,
            })}
          </h1>
          <p>{dashboard("workspaceIntro")}</p>
        </div>
      </header>
      {teaching &&
        removals.map((item) => (
          <Notice key={item.id} kind="error">
            <strong>{inbox("lecturerRemoved")}</strong>
            <p>{item.title}</p>
            {item.removal_reason && <p>{item.removal_reason}</p>}
            {(item.appeal_status === "approved" ||
              item.appeal_status === "rejected") && (
              <p>
                <strong>{appeals(item.appeal_status)}</strong>{" "}
                {item.appeal_decision_reason}
              </p>
            )}
            <Link to="/notifications">{inbox("open")}</Link>
          </Notice>
        ))}
      {((staff && jobSummary) || (companyOnly && companySummary)) && (
        <div className="dashboard-metrics">
          {metrics
            .filter(({ number }) => number !== undefined)
            .map(({ label, number, icon: Icon, color, to }) => (
              <Link
                key={label}
                className="dashboard-metric tone-card"
                data-tone={color}
                to={to}
              >
                <span>{label}</span>
                <strong>{number}</strong>
                <Icon size={22} aria-hidden="true" />
                <ArrowUpRight
                  size={16}
                  className="dashboard-metric-arrow"
                  aria-hidden="true"
                />
              </Link>
            ))}
          {canShowPersonalFinance && (
            <DashboardMonthForecast overview={monthOverview} />
          )}
        </div>
      )}
      <DashboardShortcuts
        staff={staff}
        teaching={teaching}
        clientAccount={clientAccount}
      />
      <DashboardWidgets
        actor={session!.user.id}
        teaching={teaching}
        clientAccount={clientAccount}
        jobCounts={
          staff
            ? (jobSummary?.management ?? undefined)
            : companySummary?.management
        }
      />
      <div className="dashboard-overview">
        <FinancialSummaryCards
          paidThisMonth={
            canShowPersonalFinance ? (
              <PaidThisMonth overview={monthOverview} />
            ) : undefined
          }
        />
        {teaching && jobSummary ? (
          <NextAssignments
            actor={session!.user.id}
            next={next}
            totalSessions={jobSummary.next_session_count}
            zone={zone}
          />
        ) : (
          companyOnly &&
          companySummary && (
            <CompanyUpcomingRuns
              next={companySummary.next_assignments}
              zone={zone}
              language={i18n.language}
            />
          )
        )}
      </div>
      {!staff && !clientAccount && (
        <section className="panel dashboard-account-destination">
          <h2>{t("myCourses")}</h2>
          <div className="dashboard-destination-actions">
            <TextLink to="/learning">{t("courses")}</TextLink>
          </div>
        </section>
      )}
      {(staff || clientAccount) && (
        <section
          className={hasOffers ? "dashboard-offers" : "panel dashboard-offers"}
          aria-label={offersTitle}
        >
          <div className="section-heading">
            <h2>{offersTitle}</h2>
            {staff ? (
              <TextLink to="/jobs">{dashboard("browseJobs")}</TextLink>
            ) : (
              <div className="dashboard-destination-actions">
                <TextLink to="/courses">{dashboard("courses")}</TextLink>
                <TextLink to="/my-reviews">
                  {dashboard("companyReviews")}
                </TextLink>
              </div>
            )}
          </div>
          {offersPending ? (
            <Loading />
          ) : offersError ? (
            <ErrorState retry={retryOffers} />
          ) : hasOffers ? (
            <>
              {matching && (
                <p className="dashboard-matching-hint">
                  {dashboard("matchingHint")}
                </p>
              )}
              <div className="dashboard-jobs">
                {staff
                  ? suggested
                      .slice(0, 2)
                      .map((job, index) => (
                        <JobCard key={job.id} job={job} index={index} />
                      ))
                  : companySuggestions
                      .slice(0, 2)
                      .map((job, index) => (
                        <CompanyOfferCard
                          key={job.id}
                          job={job}
                          index={index}
                          language={i18n.language}
                        />
                      ))}
              </div>
            </>
          ) : (
            <p className="dashboard-offers-empty muted">
              {staff
                ? dashboard(
                    jobSummary?.open_count ? "noSuggestedJobs" : "noOpenJobs",
                  )
                : dashboard("noCompanyOpenOffers")}
            </p>
          )}
        </section>
      )}
    </section>
  );
}
