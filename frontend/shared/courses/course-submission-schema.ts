import { z } from 'zod'

export const courseSubmissionMaxBytes = 10 * 1024 * 1024

export const courseSubmissionPage = z.strictObject({
  enabled: z.boolean(),
  can_manage: z.boolean(),
  can_upload: z.boolean(),
  next: z.uuid().nullable(),
  entries: z
    .array(
      z.strictObject({
        version_id: z.uuid(),
        name: z.string(),
        size_bytes: z.number().int().positive().max(courseSubmissionMaxBytes),
        submitted_at: z.iso.datetime({ offset: true }),
        participant: z.string().nullable(),
        can_withdraw: z.boolean(),
      }),
    )
    .max(50),
})

export type CourseSubmissionPage = z.infer<typeof courseSubmissionPage>
export type CourseSubmissionEntry = CourseSubmissionPage['entries'][number]
