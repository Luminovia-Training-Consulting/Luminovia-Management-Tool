import { DateTime } from "luxon";
import {
  compareScheduleInstants,
  validScheduleIntervals,
  zonedInstantForScheduleEdit,
} from "../../lib/dates";

import type { SessionWindow } from "../../lib/dates";
export type { SessionWindow } from "../../lib/dates";
type SessionDraft = SessionWindow & { id?: string };

type SessionCheck =
  | { sessions: SessionWindow[] }
  | { issue: "scheduleCount" | "scheduleOverlap" }
  | {
      issue:
        "scheduleStart" | "scheduleEnd" | "scheduleOrder" | "scheduleFuture";
      index: number;
    };

/** Resolve exact session windows or identify the scheduling problem for the editor. */
export function checkJobSessions(
  sessions: readonly SessionDraft[],
  zone: string,
  originals: readonly (SessionWindow & { id: string })[] = [],
  now = Date.now(),
): SessionCheck {
  if (!sessions.length || sessions.length > 60)
    return { issue: "scheduleCount" };
  const originalById = new Map(originals.map((row) => [row.id, row]));
  const nowInstant = new Date(now).toISOString();
  const result: SessionWindow[] = [];
  for (const [index, session] of sessions.entries()) {
    // The row key survives removal or reordering. Resolve each endpoint using
    // that exact source, and keep editor-only keys off the RPC payload.
    const original = session.id ? originalById.get(session.id) : undefined;
    const starts_at = zonedInstantForScheduleEdit(
      session.starts_at,
      zone,
      original?.starts_at,
      zone,
    );
    if (!starts_at) return { issue: "scheduleStart", index };
    const ends_at = zonedInstantForScheduleEdit(
      session.ends_at,
      zone,
      original?.ends_at,
      zone,
    );
    if (!ends_at) return { issue: "scheduleEnd", index };
    if (compareScheduleInstants(starts_at, ends_at)! >= 0)
      return { issue: "scheduleOrder", index };
    if (compareScheduleInstants(starts_at, nowInstant)! <= 0)
      return { issue: "scheduleFuture", index };
    result.push({ starts_at, ends_at });
  }
  return validScheduleIntervals(result)
    ? {
        sessions: result.sort((a, b) =>
          compareScheduleInstants(a.starts_at, b.starts_at)!,
        ),
      }
    : { issue: "scheduleOverlap" };
}

/** Existing callers receive the exact resolved instants or a rejected schedule. */
export function resolveJobSessions(
  sessions: readonly SessionDraft[],
  zone: string,
  originals: readonly (SessionWindow & { id: string })[] = [],
  now = Date.now(),
) {
  const checked = checkJobSessions(sessions, zone, originals, now);
  return "sessions" in checked ? checked.sessions : null;
}

export function localSessionTime(instant: string, zone: string) {
  return DateTime.fromISO(instant, { zone }).toFormat("yyyy-MM-dd'T'HH:mm");
}
