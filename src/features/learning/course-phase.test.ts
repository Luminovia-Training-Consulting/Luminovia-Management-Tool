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
