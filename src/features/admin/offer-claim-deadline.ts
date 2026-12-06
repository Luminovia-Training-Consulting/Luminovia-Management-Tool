import { DateTime } from "luxon";
import { validZone, zonedInstant } from "../../lib/dates";

/** A manually set deadline must fall before all sessions and still be in the future. */
export function validClaimDeadline(
  deadline: string | null,
  sessions: readonly { starts_at: string }[],
): boolean {
  const timestamp = deadline ? Date.parse(deadline) : Number.NaN;
  return (
    timestamp > Date.now() &&
    sessions.every(({ starts_at }) => timestamp < Date.parse(starts_at))
  );
}

/**
 * Default to the final editable minute of the deadline date, in the offer's
 * local calendar. Use today for short-notice sessions and always close before
 * the first session. A missing deadline lets the operator handle an impossible
 * time window explicitly instead of submitting an expired or ambiguous value.
 */
export function defaultClaimDeadline(
  sessions: readonly { starts_at: string | null }[],
  zone: string,
  now: DateTime<boolean> = DateTime.now(),
): string {
  if (!now.isValid || !validZone(zone)) return "";

  const today = now.setZone(zone);
  let first: DateTime | undefined;
  for (const { starts_at } of sessions) {
    if (!starts_at) continue;
    const start = DateTime.fromISO(starts_at, { zone });
    if (start.isValid && (!first || start < first)) first = start;
  }
  if (!first || first <= today) return "";

  const weekBefore = first.minus({ days: 7 });
  const deadlineDay =
    weekBefore.startOf("day") < today.startOf("day") ? today : weekBefore;
  const lastMinuteOfDay = deadlineDay.endOf("day").startOf("minute");
  const lastMinuteBeforeStart = first
    .minus({ milliseconds: 1 })
    .startOf("minute");
  let minute =
    lastMinuteOfDay < lastMinuteBeforeStart
      ? lastMinuteOfDay
      : lastMinuteBeforeStart;

  // A DST fold can make the latest wall-clock minutes ambiguous. Walk back
  // only within the intended date rather than silently choosing an offset.
  while (minute > today && minute.hasSame(deadlineDay, "day")) {
    const wallTime = minute.toISO({
      suppressSeconds: true,
      includeOffset: false,
    });
    if (wallTime && zonedInstant(wallTime, zone)) return wallTime;
    minute = minute.minus({ minutes: 1 });
  }
  return "";
}
