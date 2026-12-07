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
} from "lucide-react";
import { useAuth } from "../auth/auth-context";
import {
  hasJobStaffRole,
  hasTeachingRole,
} from "../auth/internal-capabilities";
import { profileQuery, userRolesQuery } from "../../lib/queries";
import { JobCard } from "../jobs/card";
import { jobDashboardQuery } from "../jobs/discovery-api";
import { ErrorState, Loading, Notice, TextLink } from "../../components/common";
import { validZone } from "../../lib/dates";
import { DashboardShortcuts, DashboardWidgets } from "./widgets";
import { NextAssignments } from "./next-assignments";
import { DashboardMonthForecast, PaidThisMonth } from "./monthly-outlook";
import { useDashboardMonth } from "./dashboard-month";
import { notificationPreviewQuery } from "../notifications/api";
import "../jobs/removal-appeals-i18n";
import "./i18n";
import "./dashboard.css";

/** Compose personal entry points, actual offers and confirmed assignments from shared queries. */
export function Dashboard() {
  const { t } = useTranslation();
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
  // Keep independent widgets usable while the authorized job summary loads.
  const jobSummary = jobs.isSuccess ? jobs.data : undefined;
  const suggested = jobSummary?.suggestions ?? [];
  const matching = teaching && jobSummary?.matching;
  const next = jobSummary?.next_assignments ?? [];
  return (
    <section className="dashboard-page" aria-label={t("workspace")}>
      <header className="dashboard-welcome section-banner" data-tone="violet">
        <div className="dashboard-welcome-copy">
          <h1>
            {t("greeting", {
              name: profile.data?.display_name.split(" ")[0] || "Luminovia",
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
      {staff && jobSummary && (
        <div className="dashboard-metrics">
          {[
            {
              label: "openJobs",
              number: jobSummary?.open_count,
              icon: BriefcaseBusiness,
              color: "mint",
              to: "/jobs",
            },
            {
              label: "myAssignments",
              number: jobSummary?.assignment_count,
              icon: GraduationCap,
              color: "peach",
              to: "/calendar",
            },
            {
              label: "nextSessions",
              number: jobSummary?.next_session_count,
              icon: CalendarDays,
              color: "amber",
              to: "/calendar",
            },
          ]
            .filter(
              ({ label, number }) =>
                number !== undefined && (teaching || label === "openJobs"),
            )
            .map(({ label, number, icon: Icon, color, to }) => (
              <Link
                key={label}
                className="dashboard-metric tone-card"
                data-tone={color}
                to={to}
              >
                <span>{t(label)}</span>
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
        jobCounts={jobSummary?.management ?? undefined}
      />
      <div className="dashboard-overview">
        <FinancialSummaryCards
          paidThisMonth={
            canShowPersonalFinance ? (
              <PaidThisMonth overview={monthOverview} />
            ) : undefined
          }
        />
        {teaching && jobSummary && (
          <NextAssignments
            actor={session!.user.id}
            next={next}
            totalSessions={jobSummary.next_session_count}
            zone={zone}
          />
        )}
      </div>
      {(!staff || clientAccount) && (
        <section className="panel dashboard-account-destination">
          <h2>{t(clientAccount ? "clientPortal" : "myCourses")}</h2>
          <div className="dashboard-destination-actions">
            <TextLink to={clientAccount ? "/client" : "/courses"}>
              {t(clientAccount ? "requestCourses" : "courses")}
            </TextLink>
            {clientAccount && (
              <TextLink to="/my-reviews">
                {dashboard("companyReviews")}
              </TextLink>
            )}
          </div>
        </section>
      )}
      {staff && (
        <section
          className={
            suggested.length ? "dashboard-offers" : "panel dashboard-offers"
          }
          aria-label={matching ? dashboard("matches") : t("openJobs")}
        >
          <div className="section-heading">
            <h2>{matching ? dashboard("matches") : t("openJobs")}</h2>
            <TextLink to="/jobs">{dashboard("browseJobs")}</TextLink>
          </div>
          {jobs.isPending ? (
            <Loading />
          ) : jobs.isError ? (
            <ErrorState retry={() => void jobs.refetch()} />
          ) : suggested.length ? (
            <>
              {matching && (
                <p className="dashboard-matching-hint">
                  {dashboard("matchingHint")}
                </p>
              )}
              <div className="dashboard-jobs">
                {suggested.slice(0, 2).map((job, index) => (
                  <JobCard key={job.id} job={job} index={index} />
                ))}
              </div>
            </>
          ) : (
            <p className="dashboard-offers-empty muted">
              {dashboard(
                jobSummary?.open_count ? "noSuggestedJobs" : "noOpenJobs",
              )}
            </p>
          )}
        </section>
      )}
    </section>
  );
}
