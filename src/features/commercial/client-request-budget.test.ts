import { expect, it } from "vitest";
import { clientRequestBudgetTotal } from "./client-request-budget";

const sessions = [
  {
    starts_at: "2030-03-30T08:00:00Z",
    ends_at: "2030-03-30T10:00:00Z",
  },
  {
    starts_at: "2030-03-30T11:00:00Z",
    ends_at: "2030-03-30T13:00:00Z",
  },
  {
    starts_at: "2030-03-31T07:00:00Z",
    ends_at: "2030-03-31T09:00:00Z",
  },
];

it("computes an exact amount from the declared teaching units", () => {
  expect(
    clientRequestBudgetTotal(
      19.99,
      "per_teaching_unit",
      sessions,
      "Europe/Berlin",
      7,
    ),
  ).toBe(139.93);
});

it("counts distinct local dates across a daylight-saving change", () => {
  expect(
    clientRequestBudgetTotal(
      125.01,
      "per_day",
      [...sessions].reverse(),
      "Europe/Berlin",
      7,
    ),
  ).toBe(250.02);
});

it("uses the offer's dates instead of UTC dates and treats midnight as exclusive", () => {
  expect(
    clientRequestBudgetTotal(
      100,
      "per_day",
      [
        { starts_at: "2030-06-01T23:00:00Z", ends_at: "2030-06-02T00:00:00Z" },
        { starts_at: "2030-06-02T20:00:00Z", ends_at: "2030-06-02T22:00:00Z" },
      ],
      "Europe/Berlin",
      0,
    ),
  ).toBe(100);
});

it("charges both local dates when a session continues past midnight", () => {
  expect(
    clientRequestBudgetTotal(
      80,
      "per_day",
      [{ starts_at: "2030-06-02T21:00:00Z", ends_at: "2030-06-02T23:00:00Z" }],
      "Europe/Berlin",
      0,
    ),
  ).toBe(160);
});

it("keeps a fixed total available before sessions have been entered", () => {
  expect(clientRequestBudgetTotal(800.01, "fixed_total", null, "", 0)).toBe(
    800.01,
  );
});

it("rejects invalid inputs and totals above the request budget limit", () => {
  expect(clientRequestBudgetTotal(0, "fixed_total", null, "UTC", 1)).toBeNull();
  expect(
    clientRequestBudgetTotal(10.001, "fixed_total", null, "UTC", 1),
  ).toBeNull();
  expect(clientRequestBudgetTotal(100, "per_day", null, "UTC", 1)).toBeNull();
  expect(
    clientRequestBudgetTotal(100, "per_day", sessions, "invalid", 1),
  ).toBeNull();
  expect(
    clientRequestBudgetTotal(100, "per_teaching_unit", sessions, "UTC", 1.5),
  ).toBeNull();
  expect(
    clientRequestBudgetTotal(
      500_000.01,
      "per_day",
      sessions,
      "Europe/Berlin",
      1,
    ),
  ).toBeNull();
  expect(
    clientRequestBudgetTotal(
      50,
      "per_day",
      [{ starts_at: sessions[0].ends_at, ends_at: sessions[0].starts_at }],
      "Europe/Berlin",
      1,
    ),
  ).toBeNull();
});
