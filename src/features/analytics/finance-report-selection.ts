import { z } from "zod";
import { analyticsUntil } from "./period";
import { analyticsScopes } from "./schema";

/** Navigation carries report filters; the destination still resolves authority. */
export const financeReportSelectionSchema = z
  .strictObject({
    actor: z.string(),
    scope: z.enum(analyticsScopes),
    organisation: z.uuid().nullable(),
    period: z.strictObject({ from: z.iso.date(), through: z.iso.date() }),
  })
  .refine(({ period }) => analyticsUntil(period) !== null);
export type FinanceReportSelection = z.infer<
  typeof financeReportSelectionSchema
>;
