import { z } from "zod";
import { currencyCodes } from "../courses/currencies.ts";
const currency = z.enum(currencyCodes);
const retainedInstant = z.union([
  z.iso.datetime({ offset: true }),
  z.enum(["infinity", "-infinity"]),
]);
export const earningsFields = z.strictObject({
  title: z.string(),
  lecturer_name: z.string(),
  customer_name: z.string(),
  starts_at: retainedInstant.nullable(),
  currency,
  stage: z.enum(["expected", "review", "completed", "invoiced", "paid"]),
});

/** Only CSV source fields are returned. Keep the original amount as decimal text. */
export const financeEarningsExportSchema = z.array(
  earningsFields.extend({
    total_amount: z.string().regex(/^-?[0-9]+(\.[0-9]+)?$/),
  }),
);
