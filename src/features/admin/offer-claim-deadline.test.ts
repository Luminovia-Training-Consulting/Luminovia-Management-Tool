// @vitest-environment node
import { DateTime } from "luxon";
import { describe, expect, it } from "vitest";
import { defaultClaimDeadline } from "./offer-claim-deadline";

const starts = (...timestamps: string[]) =>
  timestamps.map((starts_at) => ({ starts_at }));

describe("default claim deadline", () => {
  it("uses the end of the local date one calendar week before the first session", () => {
    expect(
      defaultClaimDeadline(
        starts("2027-01-21T00:00:00Z", "invalid", "2027-01-14T23:00:00Z"),
        "Australia/Brisbane",
        DateTime.fromISO("2027-01-01T12:00:00Z"),
      ),
    ).toBe("2027-01-08T23:59");
  });

  it("uses today's date in the selected zone for short-notice sessions", () => {
    expect(
      defaultClaimDeadline(
        starts("2027-01-05T07:00:00Z"),
        "Europe/Berlin",
        DateTime.fromISO("2027-01-03T23:15:00Z"),
      ),
    ).toBe("2027-01-04T23:59");
  });

  it("closes before the first session on the same day", () => {
    expect(
      defaultClaimDeadline(
        starts("2027-01-04T09:00:00Z"),
        "Europe/Berlin",
        DateTime.fromISO("2027-01-04T08:44:00Z"),
      ),
    ).toBe("2027-01-04T09:59");
  });

  it("keeps the local date when the week leading up to the session crosses a clock change", () => {
    expect(
      defaultClaimDeadline(
        starts("2027-04-04T06:00:00Z"),
        "Europe/Berlin",
        DateTime.fromISO("2027-03-22T12:00:00Z"),
      ),
    ).toBe("2027-03-28T23:59");
  });

  it("seeks an unambiguous wall time when the first session is in a DST fold", () => {
    expect(
      defaultClaimDeadline(
        starts("2027-10-31T01:30:00Z"),
        "Europe/Berlin",
        DateTime.fromISO("2027-10-30T22:05:00Z"),
      ),
    ).toBe("2027-10-31T01:59");
  });

  it("leaves impossible, past or invalid schedules blank", () => {
    const now = DateTime.fromISO("2027-01-04T08:44:30Z");
    expect(defaultClaimDeadline([], "Europe/Berlin", now)).toBe("");
    expect(defaultClaimDeadline(starts("invalid"), "Europe/Berlin", now)).toBe(
      "",
    );
    expect(
      defaultClaimDeadline(
        starts("2027-01-04T08:00:00Z"),
        "Europe/Berlin",
        now,
      ),
    ).toBe("");
    expect(
      defaultClaimDeadline(
        starts("2027-01-04T08:45:00Z"),
        "Europe/Berlin",
        now,
      ),
    ).toBe("");
    expect(
      defaultClaimDeadline(starts("2027-01-05T08:45:00Z"), "not/a/zone", now),
    ).toBe("");
  });
});
