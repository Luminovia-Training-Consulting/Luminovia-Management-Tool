/** Present the management-only offer workflow using labelled native tables. */
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { dateTimeOrNull, validZone } from "../../lib/dates";
import type { CourseRun } from "./data";
import type { CourseOfferGroup } from "./course-offer-status";
import type { scheduledCourseSummary } from "../learning/course-phase";

const offerGroupLabels = {
  noOffer: "courseWithoutOffer",
  draftOffer: "draft",
  openOffer: "courseOpenOffer",
  filledOffer: "courseRunAssigned",
  closedOffer: "courseClosedOffer",
  archivedRun: "archive",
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

/** Display the actual course start and assignment state without a course catalogue badge. */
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
      <div
        className="course-offer-table-scroll"
        role="region"
        aria-label={heading}
        tabIndex={0}
      >
        <table className="course-offer-table" aria-label={heading}>
          <thead>
            <tr>
              <th scope="col">{t("courseTableCourse")}</th>
              <th scope="col">{t("courseTableSchedule")}</th>
              <th scope="col">{t("courseOfferStatusFilter")}</th>
              <th scope="col">{t("courseLecturerFilter")}</th>
              <th scope="col">{t("courseTableActions")}</th>
            </tr>
          </thead>
          <tbody>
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
                return (
                  <tr
                    key={run.id}
                    data-course-run={run.id}
                    className="operations-course-row"
                  >
                    <th scope="row" className="course-offer-course">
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
                    <td className="course-offer-schedule">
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
                    <td className="course-offer-state">
                      <strong>{t(offerGroupLabels[group])}</strong>
                      {statusDetail && <small>{t(statusDetail)}</small>}
                    </td>
                    <td className="course-offer-lecturers">
                      {lecturers.join(", ") || "—"}
                    </td>
                    <td className="course-offer-actions">{actions}</td>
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
