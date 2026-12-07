/** Present the management-only offer workflow using labelled native tables. */
import "../../components/course-card.css";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { dateTimeOrNull, validZone } from "../../lib/dates";
import type { CourseRun } from "./data";
import type { CourseOfferGroup } from "./course-offer-status";
import type { scheduledCourseSummary } from "../learning/course-phase";

const offerGroupPresentation = {
  noOffer: { label: "draft", tone: "amber" },
  draftOffer: { label: "draft", tone: "amber" },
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
  group: CourseOfferGroup;
  statusDetail:
    | "listedCompany"
    | "listedMarketplace"
    | "marketplaceExpired"
    | "marketplaceStarted"
    | null;
  lecturers: string[];
  selection: ReactNode;
  actions: ReactNode;
};

/** Keep the actual course start and assignment state readable across layouts. */
export function CourseOfferTable({
  heading,
  showHeading,
  rows,
}: {
  heading: string;
  showHeading: boolean;
  rows: CourseOfferRow[];
}) {
  const { t, i18n } = useTranslation("operations");
  const CourseHeading = showHeading ? "h4" : "h3";
  return (
    <div className="course-offer-group">
      {showHeading && <h3>{heading}</h3>}
      <div className="course-offer-table-frame">
        <table className="course-offer-table" role="table" aria-label={heading}>
          <thead role="rowgroup">
            <tr role="row">
              <th role="columnheader" scope="col">
                {t("courseTableCourse")}
              </th>
              <th role="columnheader" scope="col">
                {t("courseTableSchedule")}
              </th>
              <th role="columnheader" scope="col">
                {t("courseOfferStatusFilter")}
              </th>
              <th role="columnheader" scope="col">
                {t("courseLecturerFilter")}
              </th>
              <th role="columnheader" scope="col">
                {t("courseTableActions")}
              </th>
            </tr>
          </thead>
          <tbody role="rowgroup">
            {rows.map(
              ({
                run,
                name,
                company,
                first,
                group,
                statusDetail,
                lecturers,
                selection,
                actions,
              }) => {
                const zone = validZone(run.time_zone) ? run.time_zone : "UTC";
                const dateLabel = first
                  ? dateTimeOrNull(first.instant, i18n.language, zone, "short")
                  : null;
                const state = offerGroupPresentation[group];
                return (
                  <tr
                    key={run.id}
                    role="row"
                    data-course-run={run.id}
                    className="operations-course-row"
                    data-tone={state.tone}
                  >
                    <th
                      role="rowheader"
                      scope="row"
                      className="course-offer-course"
                    >
                      <div className="course-offer-identity">
                        {selection}
                        <div>
                          <CourseHeading>{name}</CourseHeading>
                          <small>{company}</small>
                          {run.creation_origin && (
                            <small>
                              {t(`courseCreationOrigin.${run.creation_origin}`)}
                            </small>
                          )}
                        </div>
                      </div>
                    </th>
                    <td role="cell" className="course-offer-schedule">
                      <span
                        className="course-offer-cell-label"
                        aria-hidden="true"
                      >
                        {t("courseTableSchedule")}
                      </span>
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
                    </td>
                    <td role="cell" className="course-offer-state">
                      <span
                        className="course-offer-cell-label"
                        aria-hidden="true"
                      >
                        {t("courseOfferStatusFilter")}
                      </span>
                      <strong className="badge course-state-chip">
                        {t(state.label)}
                      </strong>
                      {statusDetail && <small>{t(statusDetail)}</small>}
                    </td>
                    <td role="cell" className="course-offer-lecturers">
                      <span
                        className="course-offer-cell-label"
                        aria-hidden="true"
                      >
                        {t("courseLecturerFilter")}
                      </span>
                      {lecturers.map((lecturer) => (
                        <div key={lecturer}>{lecturer}</div>
                      ))}
                      {!lecturers.length && "—"}
                    </td>
                    <td role="cell" className="course-offer-actions">
                      {actions}
                    </td>
                  </tr>
                );
              },
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}
