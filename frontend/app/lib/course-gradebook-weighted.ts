import { z } from 'zod'
import type { JsonValue } from '../../shared/generated/rust'
import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'

const uuid = z.uuid()
const timestamp = z.iso.datetime({ offset: true })

export const weightedTreatmentSchema = z.enum(['required', 'optional', 'bonus'])
export type WeightedTreatment = z.infer<typeof weightedTreatmentSchema>

export const weightedTreatmentLabels: Record<WeightedTreatment, string> = {
  required: 'Pflicht',
  optional: 'Optional',
  bonus: 'Bonus',
}

export const weightedCategorySchema = z.object({
  id: uuid,
  parent_id: uuid.nullable(),
  label: z.string().trim().min(1).max(80),
})

export const weightedPolicyItemSchema = z.object({
  key: z.string().min(1),
  weight: z.int().min(1).max(100),
  treatment: weightedTreatmentSchema,
  category_id: uuid.nullable(),
  label: z.string().nullable().optional(),
})
export type WeightedPolicyItem = z.infer<typeof weightedPolicyItemSchema>

export const weightedPolicySchema = z.object({
  version: z.int().positive(),
  threshold: z.int().min(0).max(100),
  missing_required: z.enum(['block', 'zero']),
  separate_reviewer: z.boolean(),
  items: z.array(weightedPolicyItemSchema).min(1).max(30),
  categories: z.array(weightedCategorySchema).max(15),
  created_at: timestamp,
})
export type WeightedPolicy = z.infer<typeof weightedPolicySchema>

export const weightedSourceSchema = z.object({
  key: z.string().min(1),
  label: z.string().nullable(),
})
export type WeightedSource = z.infer<typeof weightedSourceSchema>

export const weightedComponentSchema = z.object({
  key: z.string(),
  weight: z.int(),
  treatment: weightedTreatmentSchema,
  category_id: uuid.nullable().optional(),
  label: z.string().nullable().optional(),
  status: z.string(),
  score: z.number().nullable(),
})

export const weightedPreviewSchema = z.object({
  policy_version: z.int().positive(),
  threshold: z.int().min(0).max(100),
  missing_required: z.enum(['block', 'zero']),
  passed: z.boolean().nullable(),
  percent: z.number().nullable(),
  components: z.array(weightedComponentSchema),
  categories: z.array(weightedCategorySchema).optional(),
})
export type WeightedPreview = z.infer<typeof weightedPreviewSchema>

export const weightedReviewSchema = z.object({
  revision: z.int().positive(),
  policy_version: z.int().positive(),
  prior_release: z.int().nonnegative(),
  fingerprint: z.string(),
  reviewed_at: timestamp,
  own_review: z.boolean(),
  reason: z.string(),
})

export const weightedExemptionSchema = z.object({
  revision: z.int().nonnegative(),
  excused: z.boolean(),
  reason: z.string(),
})

export const weightedHistoryEntrySchema = z.object({
  revision: z.int().positive(),
  released_at: timestamp,
  result: weightedPreviewSchema,
  reason: z.string().nullable(),
})

export const weightedGradebookPageSchema = z.object({
  can_manage: z.boolean(),
  policy: weightedPolicySchema.nullable(),
  sources: z.array(weightedSourceSchema),
  preview: weightedPreviewSchema.nullable(),
  fingerprint: z.string().nullable(),
  review: weightedReviewSchema.nullable(),
  exemptions: z.record(z.string(), weightedExemptionSchema),
  latest_release: z.int().nonnegative(),
  history: z.array(weightedHistoryEntrySchema).max(20),
  next_before: z.int().positive().nullable(),
})
export type WeightedGradebookPage = z.infer<typeof weightedGradebookPageSchema>

export const weightedSourceLabels: Record<string, string> = {
  quiz: 'Wissenscheck (Quiz)',
  exam: 'Prüfung',
  text_exam: 'Schriftliche Prüfung',
}

export const weightedStatusLabels: Record<string, string> = {
  graded: 'Bewertet',
  missing: 'Offen',
  zero: '0 % (fehlend)',
  excused: 'Befreit',
  unscored: 'Unbewertet',
}

export function weightedSourceLabel(source: { key: string; label?: string | null }): string {
  return source.label?.trim() || weightedSourceLabels[source.key] || source.key
}

export async function readWeightedGradebook(
  ctx: TemplateContext,
  runId: string,
  userId: string | null = null,
  beforeRevision: number | null = null,
): Promise<WeightedGradebookPage> {
  const raw = await courseRpc(ctx, 'course_weighted_gradebook', {
    p_run_id: uuid.parse(runId),
    p_user_id: userId ? uuid.parse(userId) : null,
    p_before_revision: beforeRevision !== null ? z.int().positive().parse(beforeRevision) : null,
  })
  return weightedGradebookPageSchema.parse(raw)
}

async function weightedCommand(
  ctx: TemplateContext,
  runId: string,
  action: 'policy' | 'exempt' | 'review' | 'release',
  expectedPolicy: number,
  payload: { [key: string]: JsonValue },
): Promise<number> {
  const raw = await courseRpc(ctx, 'course_weighted_gradebook_command', {
    p_run_id: uuid.parse(runId),
    p_action: action,
    p_expected_policy: z.int().nonnegative().parse(expectedPolicy),
    p_payload: payload,
  })
  return z.object({ version: z.int().positive() }).parse(raw).version
}

export function saveWeightedPolicy(
  ctx: TemplateContext,
  runId: string,
  expectedPolicy: number,
  input: {
    threshold: number
    missing_required: 'block' | 'zero'
    separate_reviewer: boolean
    categories: Array<{ id: string; parent_id: string | null; label: string }>
    items: Array<{ key: string; weight: number; treatment: WeightedTreatment; category_id: string | null }>
  },
): Promise<number> {
  const payload = {
    threshold: z.int().min(0).max(100).parse(input.threshold),
    missing_required: input.missing_required,
    separate_reviewer: input.separate_reviewer,
    categories: z.array(weightedCategorySchema).max(15).parse(input.categories),
    items: input.items.map((item) => ({
      key: item.key,
      weight: z.int().min(1).max(100).parse(item.weight),
      treatment: weightedTreatmentSchema.parse(item.treatment),
      category_id: item.category_id,
    })),
  }
  return weightedCommand(ctx, runId, 'policy', expectedPolicy, payload)
}

export function setWeightedExemption(
  ctx: TemplateContext,
  runId: string,
  expectedPolicy: number,
  input: { userId: string; key: string; excused: boolean; reason: string; expectedExemption: number },
): Promise<number> {
  return weightedCommand(ctx, runId, 'exempt', expectedPolicy, {
    user_id: uuid.parse(input.userId),
    key: input.key,
    excused: input.excused,
    reason: z.string().trim().min(3).max(500).parse(input.reason),
    expected_exemption: z.int().nonnegative().parse(input.expectedExemption),
  })
}

export function reviewWeightedGrade(
  ctx: TemplateContext,
  runId: string,
  expectedPolicy: number,
  input: {
    userId: string
    expectedReview: number
    expectedRelease: number
    fingerprint: string
    reason: string
  },
): Promise<number> {
  const minReason = input.expectedRelease > 0 ? 3 : 0
  return weightedCommand(ctx, runId, 'review', expectedPolicy, {
    user_id: uuid.parse(input.userId),
    expected_review: z.int().nonnegative().parse(input.expectedReview),
    expected_release: z.int().nonnegative().parse(input.expectedRelease),
    fingerprint: z.string().min(1).parse(input.fingerprint),
    reason: z.string().trim().min(minReason).max(500).parse(input.reason),
  })
}

export function releaseWeightedGrade(
  ctx: TemplateContext,
  runId: string,
  expectedPolicy: number,
  input: { userId: string; expectedReview: number; expectedRelease: number },
): Promise<number> {
  return weightedCommand(ctx, runId, 'release', expectedPolicy, {
    user_id: uuid.parse(input.userId),
    expected_review: z.int().positive().parse(input.expectedReview),
    expected_release: z.int().nonnegative().parse(input.expectedRelease),
  })
}
