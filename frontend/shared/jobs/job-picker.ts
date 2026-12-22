import { z } from 'zod'
import { validZone } from '../courses/dates.ts'
import type { JobPickerCursor } from '../generated/rust/jobs-pricing.ts'
export type { JobPickerCursor }
const pickerOptionSchema = z
  .object({
    id: z.uuid(),
    title: z.string().min(1).max(200),
    customer_name: z.string().max(200),
    course_run_id: z.uuid().nullable(),
    starts_at: z.iso.datetime({ offset: true }).nullable(),
    time_zone: z.string().refine(validZone),
  })
  .strict()
export type JobPickerOption = z.infer<typeof pickerOptionSchema>
const cursorSchema = z
  .object({
    at: z.iso.datetime({ offset: true }),
    id: z.uuid(),
    fingerprint: z.string().regex(/^[0-9a-f]{32}$/),
  })
  .strict() satisfies z.ZodType<JobPickerCursor>
export const pageSchema = z
  .object({
    items: z.array(pickerOptionSchema).max(100),
    has_more: z.boolean(),
    next_cursor: cursorSchema.nullable(),
    selected: pickerOptionSchema.nullable(),
  })
  .strict()
  .superRefine((page, context) => {
    if (page.has_more !== Boolean(page.next_cursor) || (page.has_more && !page.items.length))
      context.addIssue({
        code: 'custom',
        path: ['next_cursor'],
        message: 'Invalid picker pagination',
      })
  })
export type PickerPage = z.infer<typeof pageSchema>
