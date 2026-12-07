import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Link, useLocation } from "react-router-dom";
import { ErrorState, Loading, Notice } from "../../components/common";
import { Button } from "../../components/ui/button";
import { useOnline } from "../../lib/online";
import { db } from "../../lib/supabase";
import { courseStatisticsSchema } from "./course-statistics-schema";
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
  const { search } = useLocation();
  const online = useOnline();
  const [cursors, setCursors] = useState<string[]>([]);
  const after = cursors.at(-1) ?? null;
  const statistics = useQuery({
    queryKey: ["course-statistics", actor, run, after],
    enabled: online,
    gcTime: 0,
    retry: false,
    refetchInterval: online ? 15_000 : false,
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("course_statistics", { p_run_id: run, p_after_user_id: after })
        .abortSignal(signal);
      if (error) throw error;
      return courseStatisticsSchema.parse(data);
    },
  });
  const number = new Intl.NumberFormat(i18n.language);
  const percent = new Intl.NumberFormat(i18n.language, { style: "percent" });
  const data = statistics.data;
  const recorded = data
    ? data.totals.present + data.totals.absent + data.totals.excused
    : 0;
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
                  {recorded
                    ? percent.format(data.totals.present / recorded)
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
            {data.participants.length > 0 ? (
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
                    {data.participants.map((row) => (
                      <tr key={row.user_id}>
                        <th scope="row">
                          {row.name.trim() || t("unnamedParticipant")}
                        </th>
                        <td>{number.format(row.present)}</td>
                        <td>{number.format(row.absent)}</td>
                        <td>{number.format(row.excused)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : (
              !after && <p>{t("emptyRoster")}</p>
            )}
            {(after || data.next_after) && (
              <div className="form-actions">
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!after}
                  onClick={() => setCursors(cursors.slice(0, -1))}
                >
                  {t("previous")}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={!data.next_after}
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
