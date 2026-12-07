import { DateTime } from "luxon";
import { resolveScheduleWindow } from "../../lib/dates";

export type SessionWindow = { starts_at: string; ends_at: string };

export function resolveJobSessions(
  sessions: SessionWindow[],
  zone: string,
  originals: readonly SessionWindow[] = [],
  now = Date.now(),
) {
  if (!sessions.length || sessions.length > 60) return null;
  const result: SessionWindow[] = [];
  for (const session of sessions) {
    // Match by displayed interval, so deleting or inserting a preceding day
    // cannot shift a retained exact instant to a different editor row.
    const original = originals.find(
      ({ starts_at, ends_at }) =>
        localSessionTime(starts_at, zone) === session.starts_at &&
        localSessionTime(ends_at, zone) === session.ends_at,
    );
    const window = resolveScheduleWindow(
      { ...session, time_zone: zone },
      original && { ...original, time_zone: zone },
    );
    if (!window || Date.parse(window.starts_at) <= now) return null;
    result.push(window);
  }
  result.sort((a, b) => Date.parse(a.starts_at) - Date.parse(b.starts_at));
  return result.some(
    (session, index) =>
      index > 0 &&
      Date.parse(result[index - 1].ends_at) > Date.parse(session.starts_at),
  )
    ? null
    : result;
}

export function localSessionTime(instant: string, zone: string) {
  return DateTime.fromISO(instant, { zone }).toFormat("yyyy-MM-dd'T'HH:mm");
}
