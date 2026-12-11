/** Read projections for retained contracts, invoices and invoice payments. */
import { currencyCodes } from "../../lib/currencies.ts";
import { z } from "zod";

const id = z.uuid();
const instant = z.iso.datetime({ offset: true });
const currency = z.enum(currencyCodes);
// Unlike new UI submissions, historic PostgreSQL rows can hold unbounded dates.
const unbounded = z.enum(["infinity", "-infinity"]);
const retainedInstant = z.union([instant, unbounded]);
const retainedDate = z.union([z.iso.date(), unbounded]);

export const contractRecordsSchema = z.array(
  z.strictObject({
    id,
    user_id: id,
    user_name: z.string(),
    title: z.string().max(200),
    kind: z.enum(["master", "addendum"]),
    parent_contract_id: id.nullable(),
    status: z.enum(["draft", "active", "expired"]),
    effective_from: retainedInstant,
    expires_at: retainedInstant.nullable(),
    version: z.number().int().positive(),
    document_version_id: id.nullable(),
    document_id: id.nullable(),
    sha256: z
      .string()
      .regex(/^[a-f0-9]{64}$/)
      .nullable(),
    acknowledged_at: instant.nullable(),
    created_at: instant,
  }),
);

export const invoiceRecordsSchema = z.array(
  z.strictObject({
    id,
    user_id: id,
    user_name: z.string(),
    number: z.string(),
    issued_on: retainedDate,
    due_on: retainedDate,
    currency,
    total_amount: z.number().nonnegative(),
    paid_amount: z.number().nonnegative(),
    status: z.enum(["submitted", "approved", "paid", "rejected", "cancelled"]),
    document_id: id,
    document_version_id: id,
    claim_ids: z.array(id),
    created_at: instant,
    note: z.string().max(2000),
    paid_at: retainedInstant.nullable(),
    labels: z.array(z.string()),
  }),
);

export const invoicePaymentsSchema = z.array(
  z.strictObject({
    id,
    amount: z.number().positive(),
    currency,
    paid_at: retainedInstant,
    reference: z.string().max(200),
    recorded_by_name: z.string(),
    created_at: instant,
    voided_at: instant.nullable(),
    void_reason: z.string().nullable(),
  }),
);

/** History adds only the cursor and keeps invoice records in original currencies. */
export const invoiceHistoryFiltersSchema = z.strictObject({
  search: z.string().max(160).optional(),
  status: z
    .enum(["", "submitted", "approved", "paid", "rejected", "cancelled"])
    .optional(),
  currency: z.enum(["", ...currencyCodes]).optional(),
  label: z.string().max(50).optional(),
});
export const invoiceHistoryCursorSchema = z.strictObject({
  rank: z.int().min(0).max(5),
  due: retainedDate,
  created_at: retainedInstant,
  id,
});
export const invoiceHistoryPageSchema = z.strictObject({
  items: z
    .array(
      invoiceRecordsSchema.element.extend({
        created_at: retainedInstant,
      }),
    )
    .max(80),
  next_cursor: invoiceHistoryCursorSchema.nullable(),
});
const decimal = z.string().regex(/^(0|[1-9][0-9]*)(\.[0-9]{1,2})?$/);
const invoiceOverviewAmounts = z.strictObject({
  currency,
  invoiced: decimal,
  paid: decimal,
  outstanding: decimal,
});
export const invoiceHistoryOverviewSchema = z.strictObject({
  labels: z.array(z.string()),
  totals: z.array(invoiceOverviewAmounts).max(currencyCodes.length),
  months: z
    .array(
      invoiceOverviewAmounts.extend({
        month: z.string().regex(/^[0-9]{4}-(0[1-9]|1[0-2])$/),
      }),
    )
    .max(currencyCodes.length * 12),
});

const earningsFields = z.strictObject({
  title: z.string(),
  lecturer_name: z.string(),
  customer_name: z.string(),
  starts_at: retainedInstant.nullable(),
  currency,
  stage: z.enum(["expected", "review", "completed", "invoiced", "paid"]),
});

/** Complete finance projection, including the claim and review context needed to act. */
export const financeEarningsSnapshotSchema = z.array(
  earningsFields.extend({
    claim_id: id,
    job_id: id,
    lecturer_id: id,
    ends_at: retainedInstant.nullable(),
    amount: z.number(),
    rate_unit: z.string(),
    total_amount: z.number(),
    invoice_id: id.nullable(),
    invoice_eligible_at: retainedInstant.nullable(),
    invoice_review_required: z.boolean(),
    invoice_review_reason: z
      .enum(["cancelled", "partial_delivery", "schedule_mismatch"])
      .nullable(),
    invoice_review_status: z.enum(["pending", "resolved"]).nullable(),
    invoice_review_note: z.string().nullable(),
  }),
);
export type FinanceEarning = z.infer<
  typeof financeEarningsSnapshotSchema.element
>;

/** Only CSV source fields are returned. Keep the original amount as decimal text. */
export const financeEarningsExportSchema = z.array(
  earningsFields.extend({
    total_amount: z.string().regex(/^-?[0-9]+(\.[0-9]+)?$/),
  }),
);
