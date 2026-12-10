/** Price elapsed scheduled time in integer cents, rounding once for the full block. */
import { DateTime } from "luxon";
import { compareInstantPoints, parseInstantPoint } from "../../lib/dates";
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
    const starts = parseInstantPoint(session.starts_at);
    const ends = parseInstantPoint(session.ends_at);
    if (!starts || !ends || compareInstantPoints(starts, ends) >= 0)
      return null;
    const start = DateTime.fromMillis(starts.millis, { zone });
    const last = DateTime.fromMillis(
      ends.millis - (ends.fraction === 0 ? 1 : 0),
      { zone },
    );
    if (!start.isValid || !last.isValid) return null;
    dates.push({
      first: localDayOrdinal(start),
      last: localDayOrdinal(last),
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
  let elapsed = 0n;
  for (const { starts_at, ends_at } of sessions) {
    const start = parseInstantPoint(starts_at);
    const end = parseInstantPoint(ends_at);
    if (!start || !end) return null;
    const duration =
      (BigInt(end.millis) - BigInt(start.millis)) * 1000n +
      BigInt(end.fraction - start.fraction);
    if (duration <= 0n) return null;
    elapsed += duration;
  }
  const unitDuration = unitMinutes * 60_000;
  if (elapsed <= 0n || !Number.isSafeInteger(unitDuration) || unitDuration <= 0)
    return null;
  const denominator = BigInt(unitDuration) * 1000n;
  const cents = (rateCents * elapsed + denominator / 2n) / denominator;
  const total = Number(cents);
  return Number.isSafeInteger(total)
    ? { total: total / 100, quantity: Number(elapsed) / Number(denominator) }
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

/** Price the same agreed quantity at a new rate, keeping the previous cent ratio exact. */
export function rateTotalAtSavedQuantity(
  rate: number,
  savedRate: number,
  savedTotal: number,
) {
  const amounts = [rate, savedRate, savedTotal];
  const cents = amounts.map((amount) => Math.round(amount * 100));
  if (
    cents.some(
      (value, index) =>
        !Number.isSafeInteger(value) ||
        value <= 0 ||
        value / 100 !== amounts[index],
    )
  )
    return null;
  const [newRate, oldRate, oldTotal] = cents.map(BigInt);
  const total = Number((newRate * oldTotal + oldRate / 2n) / oldRate);
  return Number.isSafeInteger(total) ? total / 100 : null;
}
