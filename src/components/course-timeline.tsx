/** Shared chronological view of course sessions and permitted history. */
import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { useOnline } from "../lib/online";
import { dateTime } from "../lib/dates";
import { SessionScroll } from "./session-scroll";

type Session = { id: string; starts_at: string; ends_at: string };
type Milestone = { id: string; at: string; label: string };

/** Attach current session facts without adding separate events to the history. */
export function CourseTimeline({
  sessions,
  milestones = [],
  history,
  label,
  language,
  zone,
  className,
  sessionDetails,
}: {
  sessions: readonly Session[];
  milestones?: readonly Milestone[];
  history?: { actor: string; courseId: string };
  label: string;
  language: string;
  zone: string;
  className: string;
  sessionDetails?: (sessionId: string) => ReactNode;
}) {
  const online = useOnline();
  const { data: events } = useQuery({
    queryKey: [
      "course-workspace",
      history?.actor,
      history?.courseId,
      "timeline",
    ],
    enabled: online && Boolean(history),
    retry: false,
    queryFn: async ({ signal }) => {
      const { readCourseMilestones } =
        await import("./course-timeline-history");
      return readCourseMilestones(history!.courseId, signal);
    },
  });
  const languageIndex = language.startsWith("de") ? 0 : 1;
  const entries = [
    ...sessions.map(({ id, starts_at, ends_at }) => ({
      id: `session:${id}`,
      at: starts_at,
      endsAt: ends_at,
      label: undefined,
      sessionId: id,
    })),
    ...milestones.map((item) => ({
      ...item,
      endsAt: undefined,
      sessionId: undefined,
    })),
    ...(online && events ? events : []).map(({ id, at, labels }) => ({
      id,
      at,
      endsAt: undefined,
      label: labels[languageIndex],
      sessionId: undefined,
    })),
  ].sort(
    (a, b) => Date.parse(a.at) - Date.parse(b.at) || a.id.localeCompare(b.id),
  );

  return (
    <SessionScroll label={label}>
      <ol className={className}>
        {entries.map(({ id, at, endsAt, label: entryLabel, sessionId }) => (
          <li key={id}>
            <div>
              <strong>{entryLabel ?? dateTime(at, language, zone)}</strong>
              {entryLabel && (
                <time dateTime={at}>{dateTime(at, language, zone)}</time>
              )}
              {endsAt && (
                <time dateTime={endsAt}>
                  {dateTime(endsAt, language, zone)}
                </time>
              )}
              {sessionId && sessionDetails?.(sessionId)}
            </div>
          </li>
        ))}
      </ol>
    </SessionScroll>
  );
}
