import { parseInstantPoint } from "../../lib/dates";
import type { SessionWindow } from "../jobs/session-schedule";

export type SchedulePriceAdjustment = { units: string; breakMinutes: string };

/** Quote reviewed quantities and breaks, rounding cents once across all sessions. */
export function adjustedScheduleQuote(
  rate: number,
  basis: "per_hour" | "per_teaching_unit",
  sessions: readonly SessionWindow[] | null,
  _zone: string,
  unitMinutes: number | null,
  adjustments: readonly SchedulePriceAdjustment[],
) {
  const cents = Math.round(rate * 100);
  const minutes = basis === "per_hour" ? 60 : unitMinutes;
  if (
    !sessions?.length ||
    !Number.isSafeInteger(cents) ||
    cents < 0 ||
    cents / 100 !== rate ||
    !minutes ||
    !Number.isSafeInteger(minutes) ||
    minutes < 1
  )
    return null;
  const denominator = BigInt(minutes) * 60_000_000n;
  let quantityNumerator = 0n;
  for (const [index, session] of sessions.entries()) {
    const adjustment = adjustments[index] ?? { units: "", breakMinutes: "" };
    const pause =
      adjustment.breakMinutes === "" ? 0 : Number(adjustment.breakMinutes);
    if (
      !/^\d+$/.test(adjustment.breakMinutes || "0") ||
      !Number.isSafeInteger(pause)
    )
      return null;
    const start = parseInstantPoint(session.starts_at);
    const end = parseInstantPoint(session.ends_at);
    if (!start || !end) return null;
    const duration =
      (BigInt(end.millis) - BigInt(start.millis)) * 1000n +
      BigInt(end.fraction - start.fraction);
    const teaching = duration - BigInt(pause) * 60_000_000n;
    if (teaching <= 0n) return null;
    if (basis === "per_teaching_unit" && adjustment.units !== "") {
      if (!/^\d+(?:\.\d{1,2})?$/.test(adjustment.units)) return null;
      const [whole, fraction = ""] = adjustment.units.split(".");
      const hundredths = BigInt(whole) * 100n + BigInt(fraction.padEnd(2, "0"));
      if (hundredths <= 0n) return null;
      quantityNumerator += (hundredths * denominator) / 100n;
    } else quantityNumerator += teaching;
  }
  const totalCents = Number(
    (BigInt(cents) * quantityNumerator + denominator / 2n) / denominator,
  );
  return Number.isSafeInteger(totalCents)
    ? {
        quantity: Number(quantityNumerator) / Number(denominator),
        total: totalCents / 100,
      }
    : null;
}
