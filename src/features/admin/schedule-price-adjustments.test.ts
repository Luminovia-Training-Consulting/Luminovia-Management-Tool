// @vitest-environment node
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

describe("local breaks and daily limits", () => {
  const split = [
    { starts_at: "2027-02-01T23:30:00Z", ends_at: "2027-02-02T02:30:00Z" },
    { starts_at: "2027-02-02T07:00:00Z", ends_at: "2027-02-02T10:00:00Z" },
    { starts_at: "2027-02-03T07:00:00Z", ends_at: "2027-02-03T08:30:00Z" },
  ];
  it("caps after adding every session that starts on the same local date", () => {
    expect(
      adjustedScheduleQuote(
        40,
        "per_teaching_unit",
        split,
        "Europe/Berlin",
        45,
        [],
        "6.25",
      ),
    ).toEqual({ quantity: 8.25, total: 330 });
    expect(
      adjustedScheduleQuote(
        40,
        "per_teaching_unit",
        split,
        "UTC",
        45,
        [],
        "6.25",
      ),
    ).toBeNull(); // This three-hour slot crosses midnight in UTC.
    expect(
      adjustedScheduleQuote(
        40,
        "per_teaching_unit",
        split,
        "Europe/Berlin",
        45,
        [{ units: "1", breakMinutes: "" }],
        "6.25",
      ),
    ).toEqual({ quantity: 7, total: 280 });
  });
  it("deducts multiple unsorted wall-clock breaks once for hourly fees", () => {
    expect(
      adjustedScheduleQuote(
        80,
        "per_hour",
        [sessions[0]],
        "Europe/Berlin",
        45,
        [
          {
            units: "",
            breakMinutes: "",
            breaks: [
              { start: "13:00", end: "13:30" },
              { start: "10:00", end: "10:15" },
            ],
          },
        ],
      ),
    ).toEqual({ quantity: 5.25, total: 420 });
  });
  it.each(["-1", "0", "32.01", "2.555", "NaN"])(
    "refuses invalid cap %s",
    (cap) => {
      expect(
        adjustedScheduleQuote(
          1,
          "per_teaching_unit",
          split,
          "Europe/Berlin",
          45,
          [],
          cap,
        ),
      ).toBeNull();
    },
  );
  it.each([
    ["08:59", "09:15"],
    ["14:30", "15:01"],
    ["11:00", "10:00"],
    ["", "10:10"],
    ["12:00", "12:00"],
    ["10:20", "10:40"],
  ])(
    "rejects outside, overlapping or incomplete breaks %s to %s",
    (start, end) => {
      expect(
        adjustedScheduleQuote(
          10,
          "per_hour",
          [sessions[0]],
          "Europe/Berlin",
          45,
          [
            {
              units: "",
              breakMinutes: "",
              breaks: [
                { start: "10:00", end: "10:30" },
                { start, end },
              ],
            },
          ],
        ),
      ).toBeNull();
    },
  );
  it.each(["2027-03-28", "2027-10-31"])(
    "rejects ambiguous or missing local times on %s",
    (date) => {
      expect(
        adjustedScheduleQuote(
          10,
          "per_hour",
          [{ starts_at: date + "T00:00:00Z", ends_at: date + "T05:00:00Z" }],
          "Europe/Berlin",
          45,
          [
            {
              units: "",
              breakMinutes: "",
              breaks: [{ start: "02:10", end: "02:30" }],
            },
          ],
        ),
      ).toBeNull();
    },
  );
});
