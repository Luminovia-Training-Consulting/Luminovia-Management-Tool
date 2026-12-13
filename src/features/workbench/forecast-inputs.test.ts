import { expect, it } from "vitest";
import { browserForecast, forecastTotals } from "./forecast-inputs";

const report = {
  from: "2026-01-01",
  until: "2026-02-01",
  time_zone: "Europe/Berlin",
  pipeline_probability: 0,
  gross_authorized: true,
  payment_basis: "lecturer_invoice_payment_records",
};
const row = {
  month: "2026-01-01",
  currency: "EUR",
  accepted_lecturer_cost: 5000,
  accepted_gross_known: 3000,
  accepted_margin_known: null,
  priced_lecturer_cost: 2000,
  unknown_gross_claims: 1,
  pipeline_lecturer_cost_known: 0,
  pipeline_gross_known: 0,
  lecturer_invoice_payments: 123.45,
};

it.each([
  [3000, 2000, 1000],
  [5500, 0, 5500],
  [1.16, 1.15, 0.01],
  [10, 12, -2],
  [null, 0, null],
  [10, null, null],
])(
  "uses only priced fees for %s gross and %s fees",
  (gross, fees, expected) => {
    const result = browserForecast({
      ...report,
      months: [
        { ...row, accepted_gross_known: gross, priced_lecturer_cost: fees },
      ],
    });
    expect(result.months[0]).toMatchObject({
      accepted_margin_known: expected,
      accepted_lecturer_cost: 5000,
      lecturer_invoice_payments: 123.45,
    });
    expect(result.months[0]).not.toHaveProperty("priced_lecturer_cost");
  },
);
it("never displays a gross result without the permission flag", () => {
  const result = browserForecast({
    ...report,
    gross_authorized: false,
    months: [row],
  });
  expect(result.months[0]).toMatchObject({
    accepted_margin_known: null,
    accepted_gross_known: null,
  });
});
it("rejects amounts beyond safe cent arithmetic", () => {
  expect(() =>
    browserForecast({
      ...report,
      months: [{ ...row, accepted_gross_known: Number.MAX_SAFE_INTEGER }],
    }),
  ).toThrow("forecast_amount_out_of_range");
});

it("summarises each currency in cents without exposing unavailable values", () => {
  const data = browserForecast({
    ...report,
    months: [
      row,
      { ...row, currency: "CHF", accepted_gross_known: null },
      { ...row, month: "2026-02-01" },
      { ...row, currency: "CHF", month: "2026-02-01" },
    ],
  });
  expect(forecastTotals(data.months)).toEqual([
    {
      currency: "EUR",
      count: 2,
      gross: 6000,
      margin: 2000,
      cost: 10000,
      payments: 246.9,
    },
    {
      currency: "CHF",
      count: 2,
      gross: null,
      margin: null,
      cost: 10000,
      payments: 246.9,
    },
  ]);
  expect(forecastTotals(data.months.slice(0, 2))).toEqual([]);
});
