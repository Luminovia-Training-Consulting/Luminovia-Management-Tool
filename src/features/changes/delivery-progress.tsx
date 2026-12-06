import { Link } from "react-router-dom";
import { ArrowRight } from "lucide-react";
import { DateTime } from "luxon";
import { useTranslation } from "react-i18next";
import { ProgressRing } from "../../components/progress-ring";
import { dateTime } from "../../lib/dates";
import type { DeliverySession } from "./delivery-schema";

type TeachingDay = { date: DateTime; sessions: DeliverySession[] };
type DeliveryCourse = {
  title: string;
  sessions: DeliverySession[];
  days: Map<string, TeachingDay>;
};

function groupSessions(sessions: DeliverySession[]) {
  const courses = new Map<string, DeliveryCourse>();
  for (const session of sessions) {
    const id = session.course_run_id ?? session.job_id;
    const course = courses.get(id) ?? {
      title: session.title,
      sessions: [],
      days: new Map<string, TeachingDay>(),
    };
    courses.set(id, course);
    const date = DateTime.fromISO(session.scheduled_start, {
      zone: session.time_zone,
    });
    const dateKey = `${date.toISODate()}/${session.time_zone}`;
    const day = course.days.get(dateKey) ?? { date, sessions: [] };
    course.days.set(dateKey, day);
    day.sessions.push(session);
    course.sessions.push(session);
  }
  return courses;
}

function TeachingProgress({
  sessions,
  label,
}: {
  sessions: DeliverySession[];
  label: string;
}) {
  const { t, i18n } = useTranslation("teachingDelivery");
  let planned = 0;
  let confirmed = 0;
  for (const session of sessions) {
    planned += session.scheduled_minutes;
    if (session.status === "confirmed" && session.submission) {
      confirmed += Math.min(session.actual_minutes, session.scheduled_minutes);
    }
  }
  const format = new Intl.NumberFormat(i18n.language, {
    maximumFractionDigits: 2,
  });
  const value = planned > 0 ? Math.round((100 * confirmed) / planned) : 0;
  const summary = t("progressMinutes", {
    confirmed: format.format(confirmed),
    planned: format.format(planned),
  });
  return (
    <div className="delivery-progress">
      <ProgressRing
        value={value}
        label={label}
        valueText={`${value}%. ${summary}`}
      />
      <span>{summary}</span>
    </div>
  );
}

export function DeliveryProgressList({
  sessions,
}: {
  sessions: DeliverySession[];
}) {
  const { t, i18n } = useTranslation("teachingDelivery");
  const courses = groupSessions(sessions);
  return (
    <div className="delivery-stack">
      <p className="muted delivery-progress-description">
        {t("progressDescription")}
      </p>
      {[...courses].map(([id, course]) => (
        <section
          key={id}
          className="panel delivery-course"
          aria-label={course.title}
        >
          <div className="delivery-course-heading">
            <h2>{course.title}</h2>
            <TeachingProgress
              sessions={course.sessions}
              label={t("courseProgress", { course: course.title })}
            />
          </div>
          <div className="delivery-stack">
            {[...course.days].map(([key, day]) => {
              const date = day.date
                .setLocale(i18n.language)
                .toLocaleString(DateTime.DATE_FULL);
              return (
                <div key={key} className="delivery-day">
                  <div className="delivery-day-heading">
                    <h3>{date}</h3>
                    <TeachingProgress
                      sessions={day.sessions}
                      label={t("dayProgress", { date })}
                    />
                  </div>
                  <ul className="delivery-items">
                    {day.sessions.map((session) => {
                      const summaryId = `delivery-session-${session.session_id}`;
                      return (
                        <li key={session.session_id}>
                          <Link
                            className="delivery-session-card"
                            to={`/delivery?session=${session.session_id}`}
                            aria-label={session.title}
                            aria-describedby={summaryId}
                            draggable={false}
                          >
                            <div id={summaryId}>
                              <strong>
                                {dateTime(
                                  session.scheduled_start,
                                  i18n.language,
                                  session.time_zone,
                                )}
                              </strong>
                              <span className="muted">
                                {session.lecturer_name} · {t(session.status)}
                              </span>
                            </div>
                            <ArrowRight size={18} aria-hidden="true" />
                          </Link>
                        </li>
                      );
                    })}
                  </ul>
                </div>
              );
            })}
          </div>
        </section>
      ))}
    </div>
  );
}
