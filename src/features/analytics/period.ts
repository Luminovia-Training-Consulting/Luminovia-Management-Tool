import { DateTime } from "luxon";
import { formatUtcDate } from "../../lib/dates";

export type AnalyticsPeriod = { from: string; through: string };
export type ForecastWindow =
  | "30"
  | "60"
  | "90"
  | "currentQuarter"
  | "quarter"
  | "currentYear"
  | "nextYear"
  | "year";

/** Present inclusive report dates without shifting them into the browser's time zone. */
export function reportDateLabel(period: AnalyticsPeriod, locale: string) {
  return `${formatUtcDate(period.from, locale)} – ${formatUtcDate(period.through, locale)}`;
}

/** Forecast dates use exclusive bounds and calendar-aware quarter/year windows. */
export function forecastPeriod(
  window: ForecastWindow,
  year: number,
  now: DateTime,
) {
  if (window === "year" || window === "currentYear" || window === "nextYear") {
    const selectedYear =
      window === "year" ? year : now.year + (window === "nextYear" ? 1 : 0);
    const from = DateTime.fromObject(
      { year: selectedYear, month: 1, day: 1 },
      { zone: now.zone },
    );
    return {
      from: from.toISODate() ?? "",
      until: from.plus({ years: 1 }).toISODate() ?? "",
    };
  }
  if (window === "quarter" || window === "currentQuarter") {
    const from = now
      .startOf("quarter")
      .plus({ quarters: window === "quarter" ? 1 : 0 });
    return {
      from: from.toISODate() ?? "",
      until: from.plus({ quarters: 1 }).toISODate() ?? "",
    };
  }
  const days = Number(window);
  return {
    from: now.toISODate() ?? "",
    until: now.plus({ days }).toISODate() ?? "",
  };
}

export const analyticsPresets = [
  "around",
  "historyYear",
  "nextQuarter",
  "nextCalendarYear",
] as const;
export const staffAnalyticsPresets = ["yearToDate", "previousQuarter"] as const;
export type AnalyticsPreset =
  (typeof analyticsPresets)[number] | (typeof staffAnalyticsPresets)[number];

export function analyticsPreset(
  preset: AnalyticsPreset,
  now: DateTime,
): AnalyticsPeriod {
  const month = now.startOf("month");
  const quarter = now.startOf("quarter");
  const nextYear = now.startOf("year").plus({ years: 1 });
  const ranges = {
    around: [
      month.minus({ months: 5 }),
      month.plus({ months: 7 }).minus({ days: 1 }),
    ],
    historyYear: [month.minus({ months: 11 }), now],
    nextQuarter: [now, now.plus({ days: 89 })],
    nextCalendarYear: [nextYear, nextYear.endOf("year")],
    yearToDate: [now.startOf("year"), now],
    previousQuarter: [
      quarter.minus({ quarters: 1 }),
      quarter.minus({ days: 1 }),
    ],
  };
  const [from, through] = ranges[preset];
  return { from: from.toISODate() ?? "", through: through.toISODate() ?? "" };
}

/** Convert the inclusive date shown in the filter to the API's exclusive bound. */
export function analyticsUntil(period: AnalyticsPeriod) {
  const from = DateTime.fromISO(period.from, { zone: "UTC" });
  const through = DateTime.fromISO(period.through, { zone: "UTC" });
  if (
    from.toISODate() !== period.from ||
    through.toISODate() !== period.through ||
    period.from < "1900-01-01" ||
    period.through >= "2200-01-01" ||
    through < from ||
    through.diff(from, "days").days >= 731
  )
    return null;
  return through.plus({ days: 1 }).toISODate();
}
