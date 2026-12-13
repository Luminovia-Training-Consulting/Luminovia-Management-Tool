import { DateTime } from "luxon";
import { parseInstantPoint, zonedInstant } from "../../lib/dates";
import type { SessionWindow } from "../jobs/session-schedule";

export type SchedulePriceAdjustment = {
  units: string;
  breakMinutes: string;
  breaks?: { start: string; end: string }[];
};

/** Quote reviewed quantities and breaks, rounding cents once across all sessions. */
export function adjustedScheduleQuote(
  rate: number,
  basis: "per_hour" | "per_teaching_unit",
  sessions: readonly SessionWindow[] | null,
  zone: string,
  unitMinutes: number | null,
  adjustments: readonly SchedulePriceAdjustment[],
  maxUnitsPerDay = "",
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
  const days = new Map<string, bigint>();
  let ceiling: bigint | null = null;
  if (maxUnitsPerDay !== "") {
    if (
      basis !== "per_teaching_unit" ||
      !/^\d+(?:\.\d{1,2})?$/.test(maxUnitsPerDay) ||
      !(Number(maxUnitsPerDay) > 0 && Number(maxUnitsPerDay) <= 32)
    )
      return null;
    ceiling =
      (BigInt(Math.round(Number(maxUnitsPerDay) * 100)) * denominator) / 100n;
  }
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
    const day = DateTime.fromMillis(start.millis, { zone }).toISODate();
    if (!day || duration <= 0n) return null;
    const windows = adjustment.breaks ?? [];
    let teaching = duration - BigInt(pause) * 60_000_000n;
    if (
      (ceiling !== null || windows.length) &&
      DateTime.fromMillis(end.millis - (end.fraction ? 0 : 1), {
        zone,
      }).toISODate() !== day
    )
      return null;
    if (windows.length) {
      if (
        windows.length > 12 ||
        adjustment.breakMinutes !== "" ||
        (basis === "per_teaching_unit" && adjustment.units !== "")
      )
        return null;
      let previousEnd = start.millis + (start.fraction ? 1 : 0);
      for (const window of [...windows].sort((a, b) =>
        a.start.localeCompare(b.start),
      )) {
        const from = zonedInstant(day + "T" + window.start, zone);
        const through = zonedInstant(day + "T" + window.end, zone);
        if (!from || !through) return null;
        const left = Date.parse(from);
        const right = Date.parse(through);
        if (
          left < previousEnd ||
          right <= left ||
          right > end.millis ||
          DateTime.fromMillis(left, { zone }).offset !==
            DateTime.fromMillis(right, { zone }).offset
        )
          return null;
        teaching -= BigInt(right - left) * 1000n;
        previousEnd = right;
      }
    }
    if (teaching <= 0n) return null;
    if (basis === "per_teaching_unit" && adjustment.units !== "") {
      if (!/^\d+(?:\.\d{1,2})?$/.test(adjustment.units)) return null;
      const [whole, fraction = ""] = adjustment.units.split(".");
      const hundredths = BigInt(whole) * 100n + BigInt(fraction.padEnd(2, "0"));
      if (hundredths <= 0n) return null;
      teaching = (hundredths * denominator) / 100n;
    }
    const daily = (days.get(day) ?? 0n) + teaching;
    days.set(day, ceiling !== null && daily > ceiling ? ceiling : daily);
  }
  let quantityNumerator = 0n;
  for (const quantity of days.values()) quantityNumerator += quantity;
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
