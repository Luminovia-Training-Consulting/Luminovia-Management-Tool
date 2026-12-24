import { z } from 'zod'
const languageCode = z.string().regex(/^[a-z]{2,3}$/)
export const teachingFormats = ['online', 'onsite', 'hybrid'] as const

export const preferences = z.object({
  version: z.number().int().nonnegative(),
  delivery_formats: z.array(z.enum(teachingFormats)).max(3),
  teaching_languages: z.array(languageCode).max(12),
  teaching_days: z.array(z.number().int().min(1).max(7)).max(7),
  teaching_start: z.string().nullable(),
  teaching_end: z.string().nullable(),
  urgent_cover: z.boolean(),
})
export const requirements = z.object({
  version: z.number().int().positive(),
  can_edit: z.boolean(),
  can_admin_override: z.boolean().optional(),
  qualification_topics: z.array(z.uuid()).max(20),
  document_evidence_required: z.boolean(),
  teaching_languages: z.array(languageCode).max(12),
})

export type LecturerPreferences = z.infer<typeof preferences>
export type JobMatchingRequirements = z.infer<typeof requirements>

export const matchingPreferencesKey = (actor: string) => ['matching-preferences', actor]
export const matchingRequirementsKey = (actor: string, job: string) => [
  'job-matching-requirements',
  actor,
  job,
]

export function teachingLanguageCodes(input: string) {
  const values = [
    ...new Set(
      input
        .toLowerCase()
        .split(/[\s,]+/)
        .filter(Boolean),
    ),
  ]
  return z.array(languageCode).max(12).parse(values)
}

export const matchingConflict = (error: unknown) =>
  z.object({ code: z.literal('40001') }).safeParse(error).success
