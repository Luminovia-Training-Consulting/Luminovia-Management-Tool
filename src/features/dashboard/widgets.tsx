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

/** Compose personal previews and capability-aware next actions without a second data store. */
export function DashboardWidgets({
  actor,
  teaching,
  jobCounts,
}: {
  actor: string;
  teaching: boolean;
  jobCounts?: { drafts: number; expired: number; upcoming: number };
}) {
  const { t } = useTranslation("dashboard");
  const permissions = useQuery(permissionsQuery(actor));
  const manage =
    !permissions.isError && Boolean(permissions.data?.includes("jobs.manage"));
  return (
    <PersonalizedWidgets
      actor={actor}
      widgets={{
        teaching_day: teaching ? (
          <TeachingDayDetails key={actor} actor={actor} />
        ) : null,
        followups:
          manage && jobCounts ? (
            <section
              className="panel dashboard-widget dashboard-followups"
              aria-label={t("followUps")}
            >
              <div className="section-heading">
                <h2>{t("followUps")}</h2>
                <ListChecks size={22} aria-hidden="true" />
              </div>
              <p className="muted dashboard-widget-hint">{t("followUpHint")}</p>
              <ul className="dashboard-preview-list">
                <li>{t("draftJobs", { count: jobCounts.drafts })}</li>
                <li>{t("upcomingUnfilled", { count: jobCounts.upcoming })}</li>
                <li>{t("expiringJobs", { count: jobCounts.expired })}</li>
              </ul>
              <TextLink to="/courses">{t("manageJobs")}</TextLink>
            </section>
          ) : null,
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
      ? { to: "/client", label: "client" }
      : { to: "/courses", label: "courses" };
  const workflow =
    staff && clientAccount
      ? { to: "/client", label: "client" }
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
