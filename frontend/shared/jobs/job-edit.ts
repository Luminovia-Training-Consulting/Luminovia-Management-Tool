import { z } from "zod";
const uuid = z.uuid();
const values = z.record(z.string(), z.json());
export const jobEditSnapshotSchema = z.object({
  job_id: uuid,
  version: z.number().int().min(0),
  assignment_id: uuid.nullable(),
  can_edit_compensation: z.boolean(),
  can_edit_gross: z.boolean(),
  compensation_cap: z
    .object({
      amount: z.number().nonnegative(),
      total_amount: z.number().nonnegative(),
      currency: z.string().regex(/^[A-Z]{3}$/),
    })
    .nullable()
    .optional(),
  fields: values,
});
export const jobEditReceiptSchema = z.object({
  job_id: uuid,
  version: z.number().int().min(0),
  assignment_id: uuid.nullable(),
  amendment_id: uuid.nullable(),
});

export type JsonJobSnapshot = z.infer<typeof jobEditSnapshotSchema>;
