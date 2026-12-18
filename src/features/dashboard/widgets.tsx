/** Optional teaching-day and management widgets, followed by common workflow shortcuts. */
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  ArrowRight,
  CalendarCheck,
  ChevronDown,
  ListChecks,
} from "lucide-react";
import { TextLink } from "../../components/common";
import { permissionsQuery } from "../../lib/queries";
import { PersonalizedWidgets, TeachingDayWidget } from "./personal";
import "./i18n";
import "./widgets.css";

/** Show today's details on entry and keep the preview mounted when collapsed. */
function TeachingDayDetails({ actor }: { actor: string }) {
  const { t } = useTranslation("dashboard");
  return (
    <details className="dashboard-teaching-details panel" open>
      <summary>
        <CalendarCheck size={22} aria-hidden="true" />
        {t("teachingDay")}
        <ChevronDown size={20} aria-hidden="true" />
      </summary>
      <TeachingDayWidget actor={actor} withinDisclosure />
    </details>
  );
}

function FollowupsCard({
  title,
  hint,
  items,
  links,
}: {
  title: string;
  hint: string;
  items: string[];
  links: Array<{ to: string; label: string }>;
}) {
  return (
    <section
      className="panel dashboard-widget dashboard-followups"
      aria-label={title}
    >
      <div className="section-heading">
        <h2>{title}</h2>
        <ListChecks size={22} aria-hidden="true" />
      </div>
      <p className="muted dashboard-widget-hint">{hint}</p>
      <ul className="dashboard-preview-list">
        {items.map((item) => (
          <li key={item}>{item}</li>
        ))}
      </ul>
      {links.length === 1 ? (
        <TextLink to={links[0].to}>{links[0].label}</TextLink>
      ) : (
        <div className="dashboard-destination-actions">
          {links.map(({ to, label }) => (
            <TextLink key={to} to={to}>
              {label}
            </TextLink>
          ))}
        </div>
      )}
    </section>
  );
}

/** Compose personal previews and capability-aware next actions without a second data store. */
export function DashboardWidgets({
  actor,
  teaching,
  clientAccount = false,
  jobCounts,
}: {
  actor: string;
  teaching: boolean;
  clientAccount?: boolean;
  jobCounts?: { drafts: number; expired: number; upcoming: number };
}) {
  const { t } = useTranslation("dashboard");
  const permissions = useQuery(permissionsQuery(actor));
  const manage =
    !permissions.isError && Boolean(permissions.data?.includes("jobs.manage"));
  const followups =
    manage && jobCounts ? (
      <FollowupsCard
        title={t("followUps")}
        hint={t("followUpHint")}
        items={[
          t("draftJobs", { count: jobCounts.drafts }),
          t("upcomingUnfilled", { count: jobCounts.upcoming }),
          t("expiringJobs", { count: jobCounts.expired }),
        ]}
        links={[{ to: "/courses", label: t("manageJobs") }]}
      />
    ) : clientAccount && jobCounts ? (
      <FollowupsCard
        title={t("companyFollowUps")}
        hint={t("companyFollowUpHint")}
        items={[
          t("companyPendingRequests", { count: jobCounts.drafts }),
          t("companyUpcomingUnfilled", { count: jobCounts.upcoming }),
          t("companyExpiringCourses", { count: jobCounts.expired }),
        ]}
        links={[
          { to: "/courses", label: t("manageCompanyCourses") },
          { to: "/my-reviews", label: t("companyReviews") },
        ]}
      />
    ) : null;
  return (
    <PersonalizedWidgets
      actor={actor}
      widgets={{
        teaching_day: teaching ? (
          <TeachingDayDetails key={actor} actor={actor} />
        ) : null,
        followups,
      }}
    />
  );
}

export function DashboardShortcuts({
  staff,
  teaching,
  clientAccount,
}: {
  staff: boolean;
  teaching: boolean;
  clientAccount: boolean;
}) {
  const { t } = useTranslation("dashboard");
  const first = staff
    ? { to: "/jobs", label: "jobs" }
    : clientAccount
      ? { to: "/courses", label: "client" }
      : { to: "/courses", label: "courses" };
  const workflow =
    staff && clientAccount
      ? { to: "/client/finance", label: "companyFinance" }
      : teaching
        ? { to: "/finance", label: "finances" }
        : { to: "/calendar", label: "openCalendar" };
  return (
    <nav className="panel dashboard-shortcuts" aria-label={t("shortcuts")}>
      <strong>{t("shortcuts")}</strong>
      {[
        { ...first, tone: "mint" },
        { ...workflow, tone: "peach" },
        { to: "/profile", label: "profile", tone: "blue" },
        { to: "/settings", label: "settings", tone: "coral" },
      ].map(({ to, label, tone }) => (
        <Link
          key={to}
          className="navigation-tile tone-card"
          data-tone={tone}
          to={to}
        >
          <span>{t(label)}</span>
          <ArrowRight size={17} aria-hidden="true" />
        </Link>
      ))}
    </nav>
  );
}
