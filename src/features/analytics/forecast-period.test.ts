// @vitest-environment node
/** Protect forecast calendar boundaries while keeping ordinary finance periods bounded. */
import { DateTime } from "luxon";
import { expect, it } from "vitest";
import { analyticsPreset, analyticsUntil, forecastPeriod } from "./period";
import {
  financePeriodSchema,
  forecastPeriodSchema,
} from "../workbench/finance-api";

const now = DateTime.fromISO("2026-11-25T14:02:00", {
  zone: "Europe/Berlin",
});

it("selects a full calendar year and the next actual calendar quarter", () => {
  expect(forecastPeriod("year", 2027, now)).toEqual({
    from: "2027-01-01",
    until: "2028-01-01",
  });
  expect(forecastPeriod("quarter", 2027, now)).toEqual({
    from: "2027-01-01",
    until: "2027-04-01",
  });
});

it("allows a leap-year forecast without widening the ordinary finance period", () => {
  const leapYear = forecastPeriod("year", 2028, now);
  expect(forecastPeriodSchema.safeParse(leapYear).success).toBe(true);
  expect(financePeriodSchema.safeParse(leapYear).success).toBe(false);
  expect(
    financePeriodSchema.safeParse({ from: "2027-01-01", until: "2027-04-04" })
      .success,
  ).toBe(true);
});

it.each([2027, 2028])(
  "selects every calendar day of %i for analytics",
  (year) => {
    const period = analyticsPreset(
      "nextCalendarYear",
      DateTime.fromISO(`${year - 1}-12-10T14:02:00`, { zone: "Europe/Berlin" }),
    );
    expect(period).toEqual({ from: `${year}-01-01`, through: `${year}-12-31` });
    expect(analyticsUntil(period)).toBe(`${year + 1}-01-01`);
  },
);
