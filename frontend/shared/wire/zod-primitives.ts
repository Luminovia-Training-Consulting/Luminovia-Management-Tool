/** Shared Zod wire primitives reused across portal libraries and shared schemas. */
import { z } from 'zod'

export const uuid = z.uuid()
export const instant = z.iso.datetime({ offset: true })
export const nonNegativeInt = z.int().nonnegative()
export const positiveInt = z.int().positive()
export const sha256Hex = z.string().regex(/^[0-9a-f]{64}$/)

export const personRefSchema = z.object({
  id: uuid,
  display_name: z.string(),
})

export const retentionHoursSchema = z.literal([0, 8, 168, 336])
export const retentionPolicySchema = z.object({
  hours: retentionHoursSchema.nullable(),
  default_hours: retentionHoursSchema,
  version: nonNegativeInt,
  can_edit: z.boolean(),
})

export function cursorPageSchema<T extends z.ZodTypeAny>(itemSchema: T, maxItems = 100) {
  return z.object({
    items: z.array(itemSchema).max(maxItems),
    has_more: z.boolean(),
    next_before_at: instant.nullable(),
    next_before_id: uuid.nullable(),
  })
}
