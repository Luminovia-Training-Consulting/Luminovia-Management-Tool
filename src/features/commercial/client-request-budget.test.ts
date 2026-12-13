// @vitest-environment node
/** Regression checks for original-currency quotes and calendar-based pricing. */
import { expect, it } from "vitest";
import { clientRequestBudgetQuote } from "./client-request-budget";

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
    clientRequestBudgetQuote(
      19.99,
      "per_teaching_unit",
      sessions,
      "Europe/Berlin",
      7,
    ),
  ).toEqual({ total: 139.93, quantity: 7 });
});

it("counts distinct local dates across a daylight-saving change", () => {
  expect(
    clientRequestBudgetQuote(
      125.01,
      "per_day",
      [...sessions].reverse(),
      "Europe/Berlin",
      7,
    ),
  ).toEqual({ total: 250.02, quantity: 2 });
});

it("uses the offer's dates instead of UTC dates and treats midnight as exclusive", () => {
  expect(
    clientRequestBudgetQuote(
      100,
      "per_day",
      [
        { starts_at: "2030-06-01T23:00:00Z", ends_at: "2030-06-02T00:00:00Z" },
        { starts_at: "2030-06-02T20:00:00Z", ends_at: "2030-06-02T22:00:00Z" },
      ],
      "Europe/Berlin",
      0,
    ),
  ).toEqual({ total: 100, quantity: 1 });
});

it("charges both local dates when a session continues past midnight", () => {
  expect(
    clientRequestBudgetQuote(
      80,
      "per_day",
      [{ starts_at: "2030-06-02T21:00:00Z", ends_at: "2030-06-02T23:00:00Z" }],
      "Europe/Berlin",
      0,
    ),
  ).toEqual({ total: 160, quantity: 2 });
});

it("keeps a fixed total available before sessions have been entered", () => {
  expect(clientRequestBudgetQuote(800.01, "fixed_total", null, "", 0)).toEqual({
    total: 800.01,
    quantity: 1,
  });
});

it("keeps the teaching date crossed by an imported end instant just after midnight", () => {
  expect(
    clientRequestBudgetQuote(
      80,
      "per_day",
      [
        {
          starts_at: "2030-06-02T21:00:00Z",
          ends_at: "2030-06-02T22:00:00.000001Z",
        },
      ],
      "Europe/Berlin",
      0,
    ),
  ).toEqual({ total: 160, quantity: 2 });
});

it("calculates hourly amounts from elapsed teaching time and rounds only the whole price", () => {
  expect(
    clientRequestBudgetQuote(
      49.99,
      "per_hour",
      [{ starts_at: "2030-03-31T00:30:00Z", ends_at: "2030-03-31T02:00:00Z" }],
      "Europe/Berlin",
      0,
    ),
  ).toEqual({ total: 74.99, quantity: 1.5 });
});

it("rejects invalid inputs and totals above the request budget limit", () => {
  expect(
    clientRequestBudgetQuote(Number.NaN, "fixed_total", null, "UTC", 1),
  ).toBeNull();
  expect(clientRequestBudgetQuote(0, "fixed_total", null, "UTC", 1)).toBeNull();
  expect(
    clientRequestBudgetQuote(10.001, "fixed_total", null, "UTC", 1),
  ).toBeNull();
  expect(clientRequestBudgetQuote(100, "per_day", null, "UTC", 1)).toBeNull();
  expect(
    clientRequestBudgetQuote(100, "per_day", sessions, "invalid", 1),
  ).toBeNull();
  expect(
    clientRequestBudgetQuote(100, "per_teaching_unit", sessions, "UTC", 1.5),
  ).toBeNull();
  expect(
    clientRequestBudgetQuote(
      500_000.01,
      "per_day",
      sessions,
      "Europe/Berlin",
      1,
    ),
  ).toBeNull();
  expect(
    clientRequestBudgetQuote(
      50,
      "per_day",
      [{ starts_at: sessions[0].ends_at, ends_at: sessions[0].starts_at }],
      "Europe/Berlin",
      1,
    ),
  ).toBeNull();
});
