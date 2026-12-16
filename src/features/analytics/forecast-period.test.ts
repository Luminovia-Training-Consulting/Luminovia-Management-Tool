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

it("keeps relative years independent of the custom year across leap day", () => {
  const leapDay = DateTime.fromISO("2028-02-29T23:45", {
    zone: "Europe/Berlin",
  });
  const current = forecastPeriod("currentYear", 2033, leapDay);
  expect(current).toEqual({ from: "2028-01-01", until: "2029-01-01" });
  expect(forecastPeriodSchema.safeParse(current).success).toBe(true);
  expect(forecastPeriod("nextYear", 2033, leapDay)).toEqual({
    from: current.until,
    until: "2030-01-01",
  });
  expect(forecastPeriod("currentQuarter", 2033, leapDay)).toEqual({
    from: "2028-01-01",
    until: "2028-04-01",
  });
});

it("uses the reporting zone when a quarter and year roll over", () => {
  const newYear = DateTime.fromISO("2027-12-31T23:15:00Z", {
    zone: "Europe/Berlin",
  });
  const current = forecastPeriod("currentQuarter", 2025, newYear);
  expect(current).toEqual({ from: "2028-01-01", until: "2028-04-01" });
  expect(forecastPeriod("quarter", 2025, newYear).from).toBe(current.until);
  expect(forecastPeriod("currentYear", 2025, newYear).from).toBe(current.from);
});

it.each([
  ["2028-03-01T23:30", "2028-03-31"],
  ["2028-10-01T00:30", "2028-10-31"],
])("counts 30 local calendar days across DST from %s", (start, until) => {
  const local = DateTime.fromISO(start, { zone: "Europe/Berlin" });
  expect(forecastPeriod("30", 2025, local)).toEqual({
    from: start.slice(0, 10),
    until,
  });
});
