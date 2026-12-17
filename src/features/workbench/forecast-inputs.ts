import { exactAmount, exactCents } from "../../lib/exact-money";
import { forecastSchema } from "./finance-schema";

/** Subtract only fees paired with known income. A fee-only assignment must
 * remain in the cost column without reducing the margin of priced courses. */
function margin(gross: number | null, paired: number | null) {
  if (gross === null || paired === null) return null;
  const income = exactCents(gross);
  const fees = exactCents(paired);
  const difference =
    income === null || fees === null ? null : exactAmount(income - fees);
  if (difference === null) throw new Error("forecast_amount_out_of_range");
  return difference;
}

/** Consume only authorised inputs. The optional full scenario stays server-calculated. */
export function browserForecast(input: unknown) {
  const report = forecastSchema.parse(input);
  return {
    ...report,
    months: report.months.map(({ priced_lecturer_cost, ...row }) => ({
      ...row,
      accepted_gross_known: report.gross_authorized
        ? row.accepted_gross_known
        : null,
      accepted_margin_known: !report.gross_authorized
        ? null
        : priced_lecturer_cost === undefined
          ? row.accepted_margin_known
          : margin(row.accepted_gross_known, priced_lecturer_cost),
    })),
  };
}

/** The installed full report also lists currencies used only in open offers.
 * Keep calendar gaps for actual commitments and receipts, excluding scenarios. */
export function paymentProjection(report: ReturnType<typeof browserForecast>) {
  const active = new Set(
    report.months
      .filter(
        (row) =>
          (row.confirmed_count ?? 0) > 0 ||
          row.lecturer_invoice_payments !== 0 ||
          row.accepted_lecturer_cost !== 0 ||
          (row.accepted_gross_known ?? 0) !== 0,
      )
      .map((row) => row.currency),
  );
  const zero = report.gross_authorized ? 0 : null;
  return {
    ...report,
    months: report.months
      .filter((row) => active.has(row.currency))
      .map((row) => ({
        ...row,
        pipeline_cost_unknown_positions: 0,
        pipeline_lecturer_cost_known: 0,
        pipeline_gross_known: zero,
        pipeline_margin_known: zero,
        pipeline_margin_unknown_positions: zero,
      })),
  };
}

type Month = ReturnType<typeof browserForecast>["months"][number];

/** Never combine currencies or fill missing financial data with zero. */
export function forecastTotals(months: readonly Month[]) {
  const groups = new Map<Month["currency"], Month[]>();
  for (const month of months) {
    const group = groups.get(month.currency);
    if (group) group.push(month);
    else groups.set(month.currency, [month]);
  }
  return Array.from(groups, ([currency, rows]) => {
    function sum(
      key:
        | "accepted_gross_known"
        | "accepted_margin_known"
        | "accepted_lecturer_cost"
        | "lecturer_invoice_payments",
    ) {
      let cents = 0;
      for (const row of rows) {
        const value = row[key];
        if (value === null) return null;
        const amount = exactCents(value);
        if (amount === null) return null;
        cents += amount;
        if (!Number.isSafeInteger(cents)) return null;
      }
      return exactAmount(cents);
    }
    return {
      currency,
      count: rows.length,
      gross: sum("accepted_gross_known"),
      margin: sum("accepted_margin_known"),
      cost: sum("accepted_lecturer_cost"),
      payments: sum("lecturer_invoice_payments"),
    };
  }).filter((group) => group.count > 1);
}
