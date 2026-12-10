/** Actor-authorized marketplace card; hidden compensation never becomes a zero-price offer. */
import { memo } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ArrowUpRight, CalendarDays, MapPin } from "lucide-react";
import type { Job } from "../../lib/types";
import { dateTime, dateTimeRange, money } from "../../lib/dates";
import type { TrainingBlockOffer } from "../training-block-import/api";
import { trainingBlockDepartment } from "../training-block-import/review-labels";
import type { MarketplaceJobCard } from "./discovery-schema";
import "./lifecycle-i18n";
import "./sick-day-i18n";
import "./card.css";
import "../commercial/platform-i18n";

/** Render the server's current quote and earliest session without inferring protected prices. */
export const JobCard = memo(function JobCard({
  job,
  index = 0,
  trainingBlock,
  marketplaceSearch,
}: {
  job: Job | MarketplaceJobCard;
  index?: number;
  trainingBlock?: TrainingBlockOffer;
  marketplaceSearch?: string;
}) {
  const { t, i18n } = useTranslation();
  const lifeText = useTranslation("jobLifecycle").t;
  const priceText = useTranslation("platform").t;
  const mode = job.delivery_summary?.mode ?? job.delivery_type;
  const locations = job.delivery_summary
    ? job.delivery_summary.locations
        .map(({ city, country }) => [city, country].filter(Boolean).join(", "))
        .filter(Boolean)
        .join(" · ")
    : job.location;
  const first =
    "first_starts_at" in job
      ? job.first_starts_at
      : job.job_sessions.reduce<string | null>(
          (earliest, session) =>
            !earliest || Date.parse(session.starts_at) < Date.parse(earliest)
              ? session.starts_at
              : earliest,
          null,
        );
  const sessions =
    "session_count" in job ? job.session_count : job.job_sessions.length;
  return (
    <article className={`job-card accent-${index % 4}`}>
      <div className="job-card-top">
        <span className="badge">{t(mode)}</span>
        {trainingBlock?.provisional && (
          <span className="badge">
            {i18n.language.startsWith("de") ? "Unter Vorbehalt" : "Provisional"}
          </span>
        )}
        {job.urgent_reopened_at && job.status === "published" ? (
          <span className="status job-urgent">{t("sickDay:urgent")}</span>
        ) : (
          <span className={`status status-${job.status}`}>{t(job.status)}</span>
        )}
      </div>
      {(job.customer_name || job.customer_hidden) && (
        <p className="job-customer">
          {job.customer_hidden ? lifeText("customerHidden") : job.customer_name}
        </p>
      )}
      <h2>
        <Link
          to={`/jobs/${job.id}`}
          state={marketplaceSearch ? { marketplaceSearch } : undefined}
        >
          {trainingBlock?.code
            ? `${trainingBlock.code} · ${job.title}`
            : job.title}
          <ArrowUpRight size={21} aria-hidden="true" />
        </Link>
      </h2>
      {trainingBlock?.department && (
        <p className="job-customer">
          {trainingBlockDepartment(
            trainingBlock.department,
            i18n.language.startsWith("de"),
          )}
        </p>
      )}
      <p className="job-excerpt">{job.description}</p>
      <div className="job-meta">
        <span>
          <CalendarDays size={16} />
          {trainingBlock
            ? dateTimeRange(
                trainingBlock.starts_at,
                trainingBlock.ends_at,
                i18n.language,
                job.time_zone,
              )
            : first
              ? dateTime(first, i18n.language, job.time_zone)
              : "—"}
        </span>
        <span>
          <MapPin size={16} />
          {locations || t(mode)}
        </span>
      </div>
      <div className="job-card-bottom">
        <div>
          <strong>
            {job.company_internal
              ? priceText("internalStaffing")
              : job.total_amount === null
                ? priceText("privateCompensation")
                : money(job.total_amount, job.currency, i18n.language)}
          </strong>
          <small>
            {!job.company_internal && `${priceText("lecturerShare")} · `}
            {trainingBlock
              ? i18n.language.startsWith("de")
                ? `${trainingBlock.session_count} Unterrichtstage`
                : `${trainingBlock.session_count} teaching days`
              : t("sessionCount", { count: sessions })}
          </small>
        </div>
        <span className="round-link" aria-hidden="true">
          <ArrowUpRight size={21} />
        </span>
      </div>
    </article>
  );
});
