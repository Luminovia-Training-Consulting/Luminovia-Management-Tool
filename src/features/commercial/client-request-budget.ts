/** Compute organization request limits from the same rate and quantity shown to the requester. */
import { validZone } from "../../lib/dates";
import type { SessionWindow } from "../jobs/session-schedule";
import { countTeachingDays, elapsedRateQuote } from "./scheduled-rate";

export const clientRequestBudgetUnits = [
  "per_teaching_unit",
  "per_day",
  "per_hour",
  "fixed_total",
] as const;
export type ClientRequestBudgetUnit = (typeof clientRequestBudgetUnits)[number];

/** Both the unit rate and final budget must fit the request price contract. */
const maxBudgetCents = 100_000_000;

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
