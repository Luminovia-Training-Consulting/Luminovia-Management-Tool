/** Compute organization request limits from the same rate and quantity shown to the requester. */
import { DateTime } from "luxon";
import { validZone } from "../../lib/dates";
import type { SessionWindow } from "../jobs/session-schedule";
import { elapsedRateQuote } from "./scheduled-rate";

export const clientRequestBudgetUnits = [
  "per_teaching_unit",
  "per_day",
  "per_hour",
  "fixed_total",
] as const;
export type ClientRequestBudgetUnit = (typeof clientRequestBudgetUnits)[number];

/** Both the unit rate and final budget must fit the request price contract. */
const maxBudgetCents = 100_000_000;
const millisecondsPerDay = 86_400_000;

function localDayOrdinal(value: DateTime<true>) {
  return (
    value.setZone("UTC", { keepLocalTime: true }).startOf("day").toMillis() /
    millisecondsPerDay
  );
}

/** Count local teaching dates across the union of all half-open sessions. */
function countTeachingDays(sessions: readonly SessionWindow[], zone: string) {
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

/**
 * Derive the company-facing cap from one rate and the selected billing basis.
 * Callers pass resolved sessions and separately validate the teaching brief against them.
 */
export function clientRequestBudgetQuote(
  amount: number,
  unit: ClientRequestBudgetUnit,
  sessions: readonly SessionWindow[] | null,
  zone: string,
  teachingUnits: number,
): { total: number; quantity: number } | null {
  const cents = Math.round(amount * 100);
  if (cents / 100 !== amount || cents <= 0 || cents > maxBudgetCents)
    return null;
  if (unit === "fixed_total") return { total: amount, quantity: 1 };
  if (!sessions?.length || !validZone(zone)) return null;
  if (unit === "per_hour") {
    const quote = elapsedRateQuote(BigInt(cents), sessions, 60);
    return quote && quote.total > 0 && quote.total <= maxBudgetCents / 100
      ? quote
      : null;
  }

  const quantity =
    unit === "per_teaching_unit"
      ? teachingUnits
      : countTeachingDays(sessions, zone);
  if (quantity === null || !Number.isSafeInteger(quantity) || quantity <= 0)
    return null;

  const totalCents = cents * quantity;
  return totalCents <= maxBudgetCents
    ? { total: totalCents / 100, quantity }
    : null;
}
