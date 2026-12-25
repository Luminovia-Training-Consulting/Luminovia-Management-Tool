import { z } from 'zod'
import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'

const uuid = z.uuid()

export const evaluationRoleSchema = z.enum(['learner', 'company', 'lecturer'])
export const evaluationKindSchema = z.enum(['lecturer', 'company', 'class', 'course', 'participant'])
export type EvaluationRole = z.infer<typeof evaluationRoleSchema>
export type EvaluationKind = z.infer<typeof evaluationKindSchema>

export const evaluationRoleLabels: Record<EvaluationRole, string> = {
  learner: 'Teilnehmende',
  company: 'Unternehmen',
  lecturer: 'Dozierende',
}

export const evaluationKindLabels: Record<EvaluationKind, string> = {
  lecturer: 'Dozierende',
  company: 'Unternehmen',
  class: 'Klasse',
  course: 'Kurs',
  participant: 'Teilnehmende',
}

export const evaluationTargetSchema = z.object({
  rater_role: evaluationRoleSchema,
  subject_kind: evaluationKindSchema,
  subject_id: uuid,
  label: z.string(),
})
export type EvaluationTarget = z.infer<typeof evaluationTargetSchema>

export const myEvaluationSchema = evaluationTargetSchema.extend({
  score: z.int().min(1).max(5),
  comment: z.string(),
  version: z.int().nonnegative(),
})
export type MyEvaluation = z.infer<typeof myEvaluationSchema>

export const evaluationSummarySchema = evaluationTargetSchema.extend({
  count: z.int().nonnegative(),
  average: z.number(),
  can_read_comments: z.boolean(),
})
export type EvaluationSummary = z.infer<typeof evaluationSummarySchema>

export const courseEvaluationsSchema = z.object({
  completed: z.boolean(),
  writable: z.boolean(),
  targets: z.array(evaluationTargetSchema),
  mine: z.array(myEvaluationSchema),
  summaries: z.array(evaluationSummarySchema),
})
export type CourseEvaluations = z.infer<typeof courseEvaluationsSchema>

export const evaluationCommentSchema = z.object({
  id: uuid,
  comment: z.string(),
  score: z.int().min(1).max(5),
})

export const evaluationCommentsPageSchema = z.object({
  items: z.array(evaluationCommentSchema).max(25),
  next: uuid.nullable(),
})
export type EvaluationCommentsPage = z.infer<typeof evaluationCommentsPageSchema>

export function evaluationKey(target: Pick<EvaluationTarget, 'rater_role' | 'subject_kind' | 'subject_id'>) {
  return `${target.rater_role}:${target.subject_kind}:${target.subject_id}`
}

export async function loadCourseEvaluations(ctx: TemplateContext, runId: string): Promise<CourseEvaluations> {
  const raw = await courseRpc(ctx, 'course_evaluations', { p_run_id: uuid.parse(runId) })
  return courseEvaluationsSchema.parse(raw)
}

export async function saveCourseEvaluation(
  ctx: TemplateContext,
  input: {
    runId: string
    raterRole: EvaluationRole
    subjectKind: EvaluationKind
    subjectId: string
    score: number
    comment: string
    expectedVersion: number
  },
): Promise<MyEvaluation> {
  const raw = await courseRpc(ctx, 'save_course_evaluation', {
    p_run_id: uuid.parse(input.runId),
    p_rater_role: evaluationRoleSchema.parse(input.raterRole),
    p_subject_kind: evaluationKindSchema.parse(input.subjectKind),
    p_subject_id: uuid.parse(input.subjectId),
    p_score: z.int().min(1).max(5).parse(input.score),
    p_comment: z.string().trim().max(2000).parse(input.comment),
    p_expected_version: z.int().nonnegative().parse(input.expectedVersion),
  })
  return myEvaluationSchema.parse(raw)
}

export async function loadCourseEvaluationComments(
  ctx: TemplateContext,
  input: {
    runId: string
    raterRole: EvaluationRole
    subjectKind: EvaluationKind
    subjectId: string
    after?: string | null
  },
): Promise<EvaluationCommentsPage> {
  const raw = await courseRpc(ctx, 'course_evaluation_comments', {
    p_run_id: uuid.parse(input.runId),
    p_rater_role: evaluationRoleSchema.parse(input.raterRole),
    p_subject_kind: evaluationKindSchema.parse(input.subjectKind),
    p_subject_id: uuid.parse(input.subjectId),
    p_after: input.after ? uuid.parse(input.after) : null,
  })
  return evaluationCommentsPageSchema.parse(raw)
}
