import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useLocation } from "react-router-dom";
import { ErrorState, Field, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import {
  courseAttendanceFilter,
  courseStatisticsSchema,
  type CourseAttendanceFilter,
  type CourseStatisticsResponse,
} from "./course-statistics-schema";
import { LecturerRating } from "./lecturer-rating";
import "./course-statistics-i18n";
import "./course-statistics.css";

export function CourseStatistics({
  actor,
  run,
  showRegister,
}: {
  actor: string;
  run: string;
  showRegister: boolean;
}) {
  const { t, i18n } = useTranslation("courseStatistics");
  const title = useId();
  const filterId = useId();
  const { search } = useLocation();
  const online = useOnline();
  const [filter, setFilter] = useState<CourseAttendanceFilter>("all");
  const [cursors, setCursors] = useState<string[]>([]);
  const after = cursors.at(-1) ?? null;
  const statistics = useQuery<CourseStatisticsResponse>({
    queryKey: ["course-statistics", actor, run, filter, after],
    enabled: online,
    gcTime: 0,
    retry: false,
    refetchInterval: online ? 15_000 : false,
    // Whole-course totals do not change with the roster filter. Keep the
    // selector focused while the new page loads, without showing old rows.
    placeholderData: (previous, query) =>
      query?.queryKey[1] === actor && query.queryKey[2] === run
        ? previous
        : undefined,
    queryFn: async ({ signal }) => {
      const args = { p_run_id: run, p_after_user_id: after };
      const request =
        filter === "all"
          ? db().rpc("course_statistics", args)
          : db().rpc("course_statistics_with_attendance_filter", {
              ...args,
              p_attendance_filter: filter,
            });
      const { data, error } = await request.abortSignal(signal);
      if (error) throw error;
      return courseStatisticsSchema.parse(data);
    },
  });
  const number = new Intl.NumberFormat(i18n.language);
  const percent = new Intl.NumberFormat(i18n.language, { style: "percent" });
  const data = statistics.data;
  const counted = data ? data.totals.present + data.totals.absent : 0;
  const recorded = counted + (data?.totals.excused ?? 0);
  return (
    <section className="course-statistics" aria-labelledby={title}>
      <h2 id={title}>{t("title")}</h2>
      {!online ? (
        <Notice>{t("offline")}</Notice>
      ) : statistics.isError ? (
        <ErrorState retry={() => void statistics.refetch()} />
      ) : !data ? (
        <Loading />
      ) : (
        <>
          <section className="panel learning-panel course-statistics-panel">
            <div className="course-statistics-title">
              <h3>{t("attendance")}</h3>
              {showRegister && (
                <Button asChild variant="secondary">
                  <Link to={{ search, hash: "#course-register" }}>
                    {t("openRegister")}
                  </Link>
                </Button>
              )}
            </div>
            <dl className="course-statistics-metrics">
              <div>
                <dt>{t("elapsedSessions")}</dt>
                <dd>{number.format(data.totals.elapsed_sessions)}</dd>
              </div>
              <div>
                <dt>{t("enrolledParticipants")}</dt>
                <dd>{number.format(data.totals.participants)}</dd>
              </div>
              <div>
                <dt>{t("attendanceRate")}</dt>
                <dd>
                  {counted
                    ? percent.format(data.totals.present / counted)
                    : "—"}
                </dd>
              </div>
              <div>
                <dt>{t("present")}</dt>
                <dd>{number.format(data.totals.present)}</dd>
              </div>
              <div>
                <dt>{t("absent")}</dt>
                <dd>{number.format(data.totals.absent)}</dd>
              </div>
              <div>
                <dt>{t("excused")}</dt>
                <dd>{number.format(data.totals.excused)}</dd>
              </div>
              <div>
                <dt>{t("unmarked")}</dt>
                <dd>
                  {number.format(
                    data.totals.elapsed_sessions * data.totals.participants -
                      recorded,
                  )}
                </dd>
              </div>
            </dl>
            <p className="muted">{t("attendanceBasis")}</p>
            {data.totals.participants > 0 && (
              <Field id={filterId} label={t("filterAttendance")}>
                <select
                  id={filterId}
                  className="course-statistics-filter"
                  value={filter}
                  onChange={(event) => {
                    const selected = courseAttendanceFilter.safeParse(
                      event.currentTarget.value,
                    );
                    if (!selected.success) return;
                    setFilter(selected.data);
                    setCursors([]);
                  }}
                >
                  {courseAttendanceFilter.options.map((value) => (
                    <option key={value} value={value}>
                      {t(`filter.${value}`)}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            {statistics.isPlaceholderData ? (
              <Loading />
            ) : data.participants.length > 0 ? (
              <div
                className="attendance-summary-scroll"
                role="region"
                aria-label={t("roster")}
                tabIndex={0}
              >
                <table className="attendance-summary-table course-statistics-table">
                  <thead>
                    <tr>
                      <th scope="col">{t("participant")}</th>
                      {(["present", "absent", "excused"] as const).map(
                        (key) => (
                          <th
                            key={key}
                            scope="col"
                            aria-label={t(key)}
                            title={t(key)}
                          >
                            <span className="course-statistics-mark-full">
                              {t(key)}
                            </span>
                            <span
                              className="course-statistics-mark-short"
                              aria-hidden="true"
                            >
                              {t(`${key}Short`)}
                            </span>
                          </th>
                        ),
                      )}
                    </tr>
                  </thead>
                  <tbody>
                    {data.participants.map((row) => {
                      const missing =
                        data.totals.elapsed_sessions -
                        row.present -
                        row.absent -
                        row.excused;
                      return (
                        <tr key={row.user_id}>
                          <th scope="row">
                            {row.name.trim() || t("unnamedParticipant")}
                            {missing > 0 && (
                              <span className="course-statistics-open-marks">
                                {t("openMarks", { count: missing })}
                              </span>
                            )}
                          </th>
                          <td>{number.format(row.present)}</td>
                          <td>{number.format(row.absent)}</td>
                          <td>{number.format(row.excused)}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            ) : (
              !after && (
                <p>{t(filter === "all" ? "emptyRoster" : "emptyFilter")}</p>
              )
            )}
            {(after || data.next_after) && (
              <div className="form-actions">
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!after || statistics.isPlaceholderData}
                  onClick={() => setCursors(cursors.slice(0, -1))}
                >
                  {t("previous")}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!data.next_after || statistics.isPlaceholderData}
                  onClick={() =>
                    data.next_after && setCursors([...cursors, data.next_after])
                  }
                >
                  {t("next")}
                </Button>
              </div>
            )}
          </section>
          <section className="panel learning-panel course-statistics-panel">
            <div className="course-statistics-title">
              <h3>{t("instructorRatings")}</h3>
              {data.premium && data.completed && (
                <Button asChild variant="secondary">
                  <Link to={{ search, hash: "#course-evaluations" }}>
                    {t("openEvaluations")}
                  </Link>
                </Button>
              )}
            </div>
            {!data.premium ? (
              <p>{t("enablePremium")}</p>
            ) : (
              <>
                <p className="muted">{t("instructorRatingRules")}</p>
                {data.lecturers.length ? (
                  <ul className="course-statistics-instructors">
                    {data.lecturers.map(({ id, name, average, count }) => (
                      <li key={id}>
                        <strong>{name.trim() || t("unnamedInstructor")}</strong>
                        <LecturerRating average={average} count={count} />
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p>{t("noInstructors")}</p>
                )}
              </>
            )}
          </section>
        </>
      )}
    </section>
  );
}
