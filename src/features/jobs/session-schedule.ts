import { DateTime } from "luxon";
import {
  compareScheduleInstants,
  resolveScheduleWindow,
  validScheduleIntervals,
} from "../../lib/dates";

export type SessionWindow = { starts_at: string; ends_at: string };
type SessionDraft = SessionWindow & { id?: string };

/** Resolve new times and preserve exact unchanged endpoints of existing rows. */
export function resolveJobSessions(
  sessions: readonly SessionDraft[],
  zone: string,
  originals: readonly (SessionWindow & { id: string })[] = [],
  now = Date.now(),
) {
  if (!sessions.length || sessions.length > 60) return null;
  const originalById = new Map(originals.map((row) => [row.id, row]));
  const nowInstant = new Date(now).toISOString();
  const result: SessionWindow[] = [];
  for (const session of sessions) {
    // The row key survives removal or reordering. Resolve each endpoint using
    // that exact source, and keep editor-only keys off the RPC payload.
    const original = session.id ? originalById.get(session.id) : undefined;
    const window = resolveScheduleWindow(
      {
        starts_at: session.starts_at,
        ends_at: session.ends_at,
        time_zone: zone,
      },
      original && { ...original, time_zone: zone },
    );
    if (!window || compareScheduleInstants(window.starts_at, nowInstant)! <= 0)
      return null;
    result.push(window);
  }
  return validScheduleIntervals(result)
    ? result.sort((a, b) => compareScheduleInstants(a.starts_at, b.starts_at)!)
    : null;
}

export function localSessionTime(instant: string, zone: string) {
  return DateTime.fromISO(instant, { zone }).toFormat("yyyy-MM-dd'T'HH:mm");
}
