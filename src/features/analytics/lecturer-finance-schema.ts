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

const instant = z.iso.datetime({ offset: true });
const assignmentCursor = z.object({ at: instant, claim_id: z.uuid() });
const assignment = z.object({
  claim_id: z.uuid(),
  job_id: z.uuid().nullable(),
  title: z.string(),
  starts_at: instant,
  ends_at: instant,
  sessions: count,
  teaching_minutes: z.number().nonnegative(),
  state: z.enum(["upcoming", "in_progress", "completed"]),
  currency: z.enum(currencyCodes),
  confirmed_fee: amount,
  gross: amount.nullable(),
  platform: amount.nullable(),
  company_internal: z.boolean(),
  fee_in_period: z.boolean(),
});

/** A bounded page carries the complete selection summary on its first request only. */
export const staffLecturerFinanceAssignmentPageSchema = z.object({
  can_gross: z.boolean().optional(),
  items: z.array(assignment).max(60),
  next_cursor: assignmentCursor.nullable(),
  summary: z
    .object({
      assignments: count,
      upcoming: count,
      in_progress: count,
      completed: count,
      currencies: z
        .array(
          currency.pick({
            currency: true,
            confirmed_fee: true,
            gross: true,
            platform: true,
            missing_gross: true,
          }),
        )
        .max(currencyCodes.length),
    })
    .nullable(),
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
export type StaffLecturerFinanceAssignment = z.infer<typeof assignment>;
export type StaffLecturerFinanceAssignmentCursor = z.infer<
  typeof assignmentCursor
>;
export type StaffLecturerFinanceAssignmentPage = z.infer<
  typeof staffLecturerFinanceAssignmentPageSchema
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

/** Apply current client capabilities to both named assignments and their per-currency summary. */
export function visibleLecturerFinanceAssignments(
  page: StaffLecturerFinanceAssignmentPage,
  allowGross: boolean,
): StaffLecturerFinanceAssignmentPage {
  if (allowGross) return page;
  return {
    ...page,
    items: page.items.map((item) => ({ ...item, gross: null, platform: null })),
    summary: page.summary && {
      ...page.summary,
      currencies: page.summary.currencies.map((entry) => ({
        ...entry,
        gross: null,
        platform: null,
        missing_gross: null,
      })),
    },
  };
}
