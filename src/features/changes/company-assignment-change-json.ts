import { z } from "zod";
import { parseInvoiceAmountCents } from "../commercial/invoice-submission";

export const assignmentChangeJsonFormat = "luminovia.assignment.change";
export const assignmentChangeJsonLimit = 128 * 1024;

const instant = z.iso.datetime({ offset: true }).refine((value) => {
  const fraction = /\.(\d+)/.exec(value)?.[1];
  return !fraction || fraction.length <= 6;
});
const amount = z
  .number()
  .refine((value) => Boolean(parseInvoiceAmountCents(String(value))));

const proposal = z.strictObject({
  format: z.literal(assignmentChangeJsonFormat),
  version: z.literal(1),
  claim_id: z.uuid(),
  source_version: z.number().int().positive(),
  reason: z.string().max(2000).optional(),
  changes: z
    .strictObject({
      title: z.string().trim().min(1).max(200).optional(),
      location: z.string().max(500).optional(),
      scope: z.string().max(12000).optional(),
      sessions: z
        .array(z.strictObject({ starts_at: instant, ends_at: instant }))
        .min(1)
        .max(60)
        .optional(),
      gross_amount: amount.optional(),
      gross_total_amount: amount.optional(),
    })
    .refine((value) => Object.keys(value).length > 0),
});

export function readAssignmentChangeJson(text: string) {
  if (
    text.length > assignmentChangeJsonLimit ||
    new TextEncoder().encode(text).length > assignmentChangeJsonLimit
  )
    return null;

  try {
    const result = proposal.safeParse(JSON.parse(text));
    return result.success ? result.data : null;
  } catch {
    return null;
  }
}
