import { describe, expect, it } from "vitest";
import { adjustedScheduleQuote } from "./schedule-price-adjustments";

const sessions = [
  { starts_at: "2027-02-01T08:00:00Z", ends_at: "2027-02-01T14:00:00Z" },
  { starts_at: "2027-02-02T08:00:00Z", ends_at: "2027-02-02T14:00:00Z" },
];
describe("adjusted schedule price", () => {
  it("uses explicit units and deducts breaks from derived units", () => {
    expect(
      adjustedScheduleQuote(
        100,
        "per_teaching_unit",
        sessions,
        "Europe/Berlin",
        45,
        [
          { units: "5", breakMinutes: "0" },
          { units: "", breakMinutes: "90" },
        ],
      ),
    ).toEqual({ quantity: 11, total: 1100 });
  });
  it("rejects zero explicit units and breaks exceeding a session", () => {
    expect(
      adjustedScheduleQuote(
        100,
        "per_teaching_unit",
        sessions,
        "Europe/Berlin",
        45,
        [{ units: "0", breakMinutes: "0" }],
      ),
    ).toBeNull();
    expect(
      adjustedScheduleQuote(100, "per_hour", sessions, "Europe/Berlin", 45, [
        { units: "", breakMinutes: "361" },
      ]),
    ).toBeNull();
  });
  it("rounds an exact half cent once over mixed quantities", () => {
    expect(
      adjustedScheduleQuote(
        0.01,
        "per_teaching_unit",
        sessions,
        "Europe/Berlin",
        45,
        [
          { units: "0.50", breakMinutes: "0" },
          { units: "0.50", breakMinutes: "0" },
        ],
      ),
    ).toEqual({ quantity: 1, total: 0.01 });
    expect(
      adjustedScheduleQuote(1, "per_hour", [sessions[0]], "Europe/Berlin", 45, [
        { units: "", breakMinutes: "360" },
      ]),
    ).toBeNull();
  });
});
