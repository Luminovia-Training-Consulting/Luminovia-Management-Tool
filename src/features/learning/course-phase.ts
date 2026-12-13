export const coursePhases = [
  "current",
  "upcoming",
  "completed",
  "unscheduled",
] as const;

export type CoursePhase = (typeof coursePhases)[number];
export type CoursePhaseSelection = "all" | CoursePhase;

/** Share readable phase colours across independently scoped course lists. */
export const coursePhaseTone = {
  current: "mint",
  upcoming: "blue",
  completed: "violet",
  unscheduled: "peach",
} as const satisfies Record<CoursePhase, string>;

/** Return the current phase and the next instant that can change it. */
export function coursePhaseWindow(
  start: string | null,
  end: string | null,
  now: number,
) {
  return phaseWindowFromInstants(
    start ? Date.parse(start) : NaN,
    end ? Date.parse(end) : NaN,
    now,
  );
}

function phaseWindowFromInstants(
  begins: number,
  ends: number,
  now: number,
): { phase: CoursePhase; nextBoundary: number } {
  if (!Number.isFinite(begins) || !Number.isFinite(ends) || ends <= begins)
    return { phase: "unscheduled", nextBoundary: Infinity };
  if (now < begins) return { phase: "upcoming", nextBoundary: begins };
  if (now < ends) return { phase: "current", nextBoundary: ends };
  return { phase: "completed", nextBoundary: Infinity };
}

type CourseSessionDates = { starts_at: string; ends_at: string };

/** Classify the schedule and retain the first valid instant for its date display. */
export function scheduledCourseSummary(
  sessions: CourseSessionDates[],
  now: number,
) {
  let first = Infinity;
  let firstIso: string | null = null;
  let last = -Infinity;
  for (const session of sessions) {
    const start = Date.parse(session.starts_at);
    const end = Date.parse(session.ends_at);
    if (Number.isFinite(start) && Number.isFinite(end) && end > start) {
      if (start < first) {
        first = start;
        firstIso = session.starts_at;
      }
      last = Math.max(last, end);
    }
  }
  return {
    ...phaseWindowFromInstants(first, last, now),
    first: firstIso === null ? null : { iso: firstIso, instant: first },
    last: Number.isFinite(last) ? last : null,
  };
}

/** Order all scheduled courses by their temporal relevance, leaving undated ones last. */
export function compareCourseSchedules(
  a: ReturnType<typeof scheduledCourseSummary>,
  b: ReturnType<typeof scheduledCourseSummary>,
) {
  const rank = { current: 0, upcoming: 1, completed: 2, unscheduled: 3 };
  const phaseDifference = rank[a.phase] - rank[b.phase];
  if (phaseDifference) return phaseDifference;
  if (a.phase === "completed") return (b.last ?? 0) - (a.last ?? 0);
  return (a.first?.instant ?? 0) - (b.first?.instant ?? 0);
}
