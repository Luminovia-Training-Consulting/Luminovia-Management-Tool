/** Present the course offer workflow using responsive, labelled course cards. */
import "../../components/course-card.css";
import { useId, type CSSProperties, type ReactNode } from "react";
import { Link } from "react-router-dom";
import "./course-offer-cards.css";
import { useTranslation } from "react-i18next";
import { dateTimeOrNull, validZone } from "../../lib/dates";
import type { CourseRun } from "./data";
import type { CourseOfferGroup } from "./course-offer-status";
import {
  coursePhaseTone,
  type scheduledCourseSummary,
} from "../learning/course-phase";
import { LecturerDirectLinks } from "./lecturer-direct-links";

const offerGroupPresentation = {
  noOffer: { label: "courseRunTemplate", tone: "amber" },
  draftOffer: { label: "courseRunTemplate", tone: "amber" },
  openOffer: { label: "courseOpenOffer", tone: "blue" },
  filledOffer: { label: "courseRunAssigned", tone: "mint" },
  closedOffer: { label: "courseClosedOffer", tone: "violet" },
  archivedRun: { label: "archive", tone: "coral" },
} as const;

type CourseOfferRow = {
  run: CourseRun;
  name: string;
  company: string;
  first: ReturnType<typeof scheduledCourseSummary>["first"];
  phase: ReturnType<typeof scheduledCourseSummary>["phase"];
  group: CourseOfferGroup;
  statusDetail:
    | "listedCompany"
    | "listedMarketplace"
    | "marketplaceExpired"
    | "marketplaceStarted"
    | null;
  lecturers: { id?: string; name: string }[];
  accentStyle: CSSProperties | undefined;
  preparation: ReactNode;
  selection: ReactNode;
  actions: ReactNode;
};

/** Keep the actual course start and assignment state readable across layouts. */
export function CourseOfferTable({
  heading,
  rows,
  showLecturerActions = false,
}: {
  heading: string;
  rows: CourseOfferRow[];
  showLecturerActions?: boolean;
}) {
  const { t, i18n } = useTranslation("operations");
  const id = useId();
  return (
    <div className="course-offer-group">
      <ul className="management-course-grid" aria-label={heading} role="list">
        {rows.map(
          ({
            run,
            name,
            company,
            first,
            phase,
            group,
            statusDetail,
            lecturers,
            accentStyle,
            preparation,
            selection,
            actions,
          }) => {
            const zone = validZone(run.time_zone) ? run.time_zone : "UTC";
            const dateLabel = first
              ? dateTimeOrNull(first.instant, i18n.language, zone, "short")
              : null;
            const state = offerGroupPresentation[group];
            const titleId = `${id}-${run.id}`;
            return (
              <li key={run.id}>
                <article
                  className="panel course-card-surface management-course-card"
                  aria-labelledby={titleId}
                  data-course-run={run.id}
                  data-course-tone={state.tone}
                  style={accentStyle}
                >
                  <div className="management-course-identity">
                    {selection}
                    <div>
                      <h3 id={titleId}>{name}</h3>
                      <p>{company}</p>
                      {run.creation_origin && (
                        <small>
                          {t(`courseCreationOrigin.${run.creation_origin}`)}
                        </small>
                      )}
                    </div>
                  </div>
                  <div className="management-course-status">
                    <strong
                      className="badge course-state-chip"
                      data-tone={state.tone}
                    >
                      {t(
                        group === "noOffer" && run.published
                          ? "marketplaceMissing"
                          : state.label,
                      )}
                    </strong>
                    <span
                      className="badge course-state-chip"
                      data-tone={coursePhaseTone[phase]}
                    >
                      {t(`learning:phaseLabel.${phase}`)}
                    </span>
                    {statusDetail && <small>{t(statusDetail)}</small>}
                  </div>
                  <dl className="management-course-facts">
                    <div>
                      <dt>{t("courseTableSchedule")}</dt>
                      <dd>
                        {first && dateLabel ? (
                          <>
                            <time dateTime={first.iso}>{dateLabel}</time>
                            <small>
                              {t("courseSessionCount", {
                                count: run.course_sessions.length,
                              })}{" "}
                              · {zone}
                            </small>
                          </>
                        ) : (
                          t("courseDatesMissing")
                        )}
                      </dd>
                    </div>
                    <div>
                      <dt>{t("courseLecturerFilter")}</dt>
                      <dd>
                        {lecturers.length
                          ? lecturers.map((lecturer) =>
                              lecturer.id ? (
                                <span
                                  key={lecturer.id}
                                  className="course-lecturer-entry"
                                >
                                  <Link to={`/people/${lecturer.id}`}>
                                    {lecturer.name}
                                  </Link>
                                  {showLecturerActions && (
                                    <LecturerDirectLinks
                                      lecturerId={lecturer.id}
                                    />
                                  )}
                                </span>
                              ) : (
                                <span key={lecturer.name}>{lecturer.name}</span>
                              ),
                            )
                          : "—"}
                      </dd>
                    </div>
                  </dl>
                  {preparation}
                  <div className="management-course-actions">{actions}</div>
                </article>
              </li>
            );
          },
        )}
      </ul>
    </div>
  );
}
