/** Price elapsed scheduled time in integer cents, rounding once for the full block. */
import { DateTime } from "luxon";
import type { SessionWindow } from "../jobs/session-schedule";

/** Count distinct teaching dates in the course's local time zone. */
export function countTeachingDays(
  sessions: readonly SessionWindow[],
  zone: string,
) {
  const millisecondsPerDay = 86_400_000;
  const localDayOrdinal = (value: DateTime) =>
    value.setZone("UTC", { keepLocalTime: true }).startOf("day").toMillis() /
    millisecondsPerDay;
  const dates = [];
  for (const session of sessions) {
    const start = DateTime.fromISO(session.starts_at, { zone });
    const end = DateTime.fromISO(session.ends_at, { zone });
    if (!start.isValid || !end.isValid || end <= start) return null;
    dates.push({
      first: localDayOrdinal(start),
      last: localDayOrdinal(end.minus({ milliseconds: 1 })),
    });
  }
  dates.sort((left, right) => left.first - right.first);

  let count = 0;
  let coveredThrough = Number.NEGATIVE_INFINITY;
  for (const { first, last } of dates) {
    count += Math.max(0, last - Math.max(first, coveredThrough + 1) + 1);
    coveredThrough = Math.max(coveredThrough, last);
  }
  return count;
}

export function elapsedRateQuote(
  rateCents: bigint,
  sessions: readonly SessionWindow[],
  unitMinutes: number,
) {
  let elapsed = 0;
  for (const { starts_at, ends_at } of sessions) {
    const duration = Date.parse(ends_at) - Date.parse(starts_at);
    if (!Number.isSafeInteger(duration) || duration <= 0) return null;
    elapsed += duration;
  }
  const unitDuration = unitMinutes * 60_000;
  if (
    !Number.isSafeInteger(elapsed) ||
    elapsed <= 0 ||
    !Number.isSafeInteger(unitDuration) ||
    unitDuration <= 0
  )
    return null;
  const denominator = BigInt(unitDuration);
  const cents = (rateCents * BigInt(elapsed) + denominator / 2n) / denominator;
  const total = Number(cents);
  return Number.isSafeInteger(total)
    ? { total: total / 100, quantity: elapsed / unitDuration }
    : null;
}

/** Apply one unit rate to the reviewed schedule. Never guess a missing quantity. */
export function scheduledRateQuote(
  amount: number,
  basis: "per_day" | "per_hour" | "per_teaching_unit",
  sessions: readonly SessionWindow[] | null,
  zone: string,
  teachingUnitMinutes: number | null,
) {
  const cents = Math.round(amount * 100);
  if (
    !Number.isSafeInteger(cents) ||
    cents < 0 ||
    cents / 100 !== amount ||
    !sessions?.length
  )
    return null;
  if (basis !== "per_day") {
    const unitMinutes = basis === "per_hour" ? 60 : teachingUnitMinutes;
    return unitMinutes === null
      ? null
      : elapsedRateQuote(BigInt(cents), sessions, unitMinutes);
  }

  const quantity = countTeachingDays(sessions, zone);
  if (!quantity || !Number.isSafeInteger(cents * quantity)) return null;
  return { total: (cents * quantity) / 100, quantity };
}
