/** Shared contract for the limited staff account picker and lecturer finance projection. */
import { z } from "zod";
import { currencyCodes } from "../../lib/currencies.ts";

const account = z.object({ id: z.uuid(), display_name: z.string() });
const count = z.number().int().nonnegative();
// Monetary totals cross the API as exact decimals. Cash can be negative after repayments.
const amount = z.string().regex(/^-?\d+(?:\.\d+)?$/);
const currency = z.object({
  currency: z.enum(currencyCodes),
  confirmed_fee: amount,
  invoiced: amount,
  outstanding: amount,
  paid: amount,
  gross: amount.nullable(),
  platform: amount.nullable(),
  missing_gross: count.nullable(),
  invoice_count: count,
});

const bucket = z.object({
  assignments: count,
  sessions: count,
  teaching_minutes: z.number().nonnegative(),
  currencies: z.array(currency).max(currencyCodes.length),
});

export const staffLecturerFinanceAccountsSchema = z.array(account).max(50);
export const staffLecturerFinanceReportSchema = z.object({
  lecturer: account,
  time_zone: z.string(),
  can_gross: z.boolean(),
  totals: bucket,
  months: z
    .array(bucket.extend({ month: z.iso.date() }))
    .min(1)
    .max(26),
});

export type StaffLecturerFinanceAccount = z.infer<typeof account>;
export type StaffLecturerFinanceReport = z.infer<
  typeof staffLecturerFinanceReportSchema
>;

/** Apply current client capabilities to the admitted report before displaying or releasing it. */
export function visibleLecturerFinance(
  report: StaffLecturerFinanceReport,
  allowGross: boolean,
): StaffLecturerFinanceReport {
  if (report.can_gross && allowGross) return report;
  const redact = (value: z.infer<typeof bucket>) => ({
    ...value,
    currencies: value.currencies.map((entry) => ({
      ...entry,
      gross: null,
      platform: null,
      missing_gross: null,
    })),
  });
  return {
    ...report,
    can_gross: false,
    totals: redact(report.totals),
    months: report.months.map((month) => ({
      ...redact(month),
      month: month.month,
    })),
  };
}
