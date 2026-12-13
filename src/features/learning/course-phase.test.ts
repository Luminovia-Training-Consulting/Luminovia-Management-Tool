// @vitest-environment node
import { expect, it } from "vitest";
import { coursePhaseWindow, scheduledCourseSummary } from "./course-phase";

const start = "2026-11-23T09:00:00+10:00";
const end = "2026-11-23T11:00:00+10:00";

it("switches status at the exact start and end instants", () => {
  const begins = Date.parse(start);
  const ends = Date.parse(end);
  expect(coursePhaseWindow(start, end, begins - 1)).toEqual({
    phase: "upcoming",
    nextBoundary: begins,
  });
  expect(coursePhaseWindow(start, end, begins)).toEqual({
    phase: "current",
    nextBoundary: ends,
  });
  expect(coursePhaseWindow(start, end, ends)).toEqual({
    phase: "completed",
    nextBoundary: Infinity,
  });
  expect(coursePhaseWindow(null, null, ends).phase).toBe("unscheduled");
});

it("treats a multi-session course as ongoing between dated sessions", () => {
  const dates = [
    {
      starts_at: "2026-11-25T09:00:00+10:00",
      ends_at: "2026-11-25T11:00:00+10:00",
    },
    { starts_at: start, ends_at: end },
  ];
  expect(
    scheduledCourseSummary(dates, Date.parse("2026-11-24T00:00:00Z")).phase,
  ).toBe("current");
  expect(
    scheduledCourseSummary(dates, Date.parse("2026-11-25T03:00:00Z")).phase,
  ).toBe("completed");
  expect(scheduledCourseSummary([], Date.parse(end)).phase).toBe("unscheduled");
});

it("sorts ongoing, upcoming, completed newest first, then undated courses", async () => {
  const { compareCourseSchedules } = await import("./course-phase");
  const now = Date.parse("2026-06-15T00:00:00Z");
  const schedule = (start: string, end: string) =>
    scheduledCourseSummary([{ starts_at: start, ends_at: end }], now);
  const entries = [
    ["old", schedule("2025-01-01", "2025-02-01")],
    ["later", schedule("2027-01-01", "2027-02-01")],
    ["undated", scheduledCourseSummary([], now)],
    ["recent", schedule("2026-05-01", "2026-06-01")],
    ["near", schedule("2026-07-01", "2026-08-01")],
    ["current", schedule("2026-06-01", "2026-06-30")],
  ] as const;
  expect(
    [...entries]
      .sort((a, b) => compareCourseSchedules(a[1], b[1]))
      .map(([name]) => name),
  ).toEqual(["current", "near", "later", "recent", "old", "undated"]);
});
