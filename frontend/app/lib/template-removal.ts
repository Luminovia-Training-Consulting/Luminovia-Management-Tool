import { z } from 'zod'
import {
  checkDeletionAttempt,
  deletionAccessSchema as capability,
  deletionCountSchema as count,
  deletionFailure as templateFailure,
  deletionIdSchema as id,
  deletionPlanBaseSchema,
  deletionReceiptSchema as receipt,
  deletionRequest,
  parseDeletionReceipt,
} from './entity-removal'
import { linkedRuns, type CourseTemplate, type TemplateContext } from './template-library'

export { templateFailure }

const kind = 'course_template'
const plan = deletionPlanBaseSchema.extend({
  kind: z.literal(kind),
  counts: z.strictObject({
    'public.course_templates': z.literal(1),
    'public.course_template_topics': count.optional(),
    'private.course_template_planning_budgets': count.optional(),
  }),
})
export type TemplateAccess = z.infer<typeof capability>
export type TemplatePlan = z.infer<typeof plan>
export type TemplateReceipt = z.infer<typeof receipt>
export type TemplateAttempt = { target: string; plan_id: string; request_id: string }
const runKind = 'course_run'
const runPlan = deletionPlanBaseSchema.extend({
  kind: z.literal(runKind),
  counts: z.record(z.string(), count).refine((rows) => rows['public.course_runs'] === 1),
})
export type RunPlan = z.infer<typeof runPlan>
export function mayDeleteRun(access: TemplateAccess) {
  return access.kinds.includes(runKind)
}
export function parseRunPlan(data: unknown, target: string) {
  const parsed = runPlan.parse(data)
  if (parsed.id !== target) throw new Error('target_mismatch')
  return parsed
}
export function runAttempt(review: RunPlan, target: string, acknowledged: boolean, text: string) {
  return checkDeletionAttempt(parseRunPlan(review, target), target, acknowledged, text, { trim: false })
}

export function mayReview(access: TemplateAccess | undefined, row: CourseTemplate, canManageCourses = false) {
  return (
    !!access?.kinds.includes(kind) &&
    (access.can_admin ||
      canManageCourses ||
      Boolean(row.owner_organisation_id && !row.building_block_id && !row.building_block_source_id))
  )
}

export function parseTemplatePlan(data: unknown, target: string) {
  const result = plan.parse(data)
  if (result.id !== target) throw new Error('target_mismatch')
  return result
}

export function templateAttempt(
  review: TemplatePlan,
  target: string,
  acknowledged: boolean,
  text: string,
): TemplateAttempt {
  return checkDeletionAttempt(parseTemplatePlan(review, target), target, acknowledged, text, { trim: false })
}

export function templateReceipt(data: unknown, target: string, operation?: string) {
  return parseDeletionReceipt(kind, data, target, operation)
}

export function pendingTemplates(data: unknown) {
  return pending(data, kind)
}
function pending(data: unknown, expected: typeof kind | typeof runKind) {
  return z
    .object({ items: z.array(receipt) })
    .parse(data)
    .items.filter((item) => item.kind === expected && item.status !== 'completed')
}

export async function templateAccess(ctx: TemplateContext) {
  return capability.parse(await deletionRequest(ctx, 'access'))
}
export async function templateOperations(ctx: TemplateContext) {
  return pendingTemplates(await deletionRequest(ctx, 'operations'))
}
export async function reviewTemplate(ctx: TemplateContext, row: CourseTemplate, canManageCourses = false) {
  if (!mayReview(await templateAccess(ctx), row, canManageCourses)) throw new Error('denied')
  const linked = await linkedRuns(ctx, row.id)
  if (linked.length) return { linked }
  const data = await deletionRequest(ctx, 'preview', { kind, id: id.parse(row.id) })
  return { linked, plan: parseTemplatePlan(data, row.id) }
}

// Reusing the exact plan and request ID is the only safe retry after a lost response.
export async function confirmTemplate(ctx: TemplateContext, attempt: TemplateAttempt) {
  return confirmDeletion(ctx, attempt, kind)
}
async function confirmDeletion(
  ctx: TemplateContext,
  attempt: TemplateAttempt,
  expected: typeof kind | typeof runKind,
) {
  const data = await deletionRequest(ctx, 'confirm', {
    plan_id: id.parse(attempt.plan_id),
    request_id: id.parse(attempt.request_id),
    confirmation: 'DELETE',
  })
  return parseDeletionReceipt(expected, data, attempt.target)
}

export async function resumeTemplate(ctx: TemplateContext, previous: TemplateReceipt) {
  return resumeDeletion(ctx, previous, kind)
}
async function resumeDeletion(
  ctx: TemplateContext,
  previous: TemplateReceipt,
  expected: typeof kind | typeof runKind,
) {
  const current = parseDeletionReceipt(expected, previous, previous.id)
  if (current.status === 'completed') throw new Error('already_completed')
  const data = await deletionRequest(ctx, 'operations/' + current.operation_id, {})
  return parseDeletionReceipt(expected, data, current.id, current.operation_id)
}

export async function runOperations(ctx: TemplateContext) {
  if (!mayDeleteRun(await templateAccess(ctx))) return undefined
  return pending(await deletionRequest(ctx, 'operations'), runKind)
}
export async function reviewRun(ctx: TemplateContext, target: string) {
  if (!mayDeleteRun(await templateAccess(ctx))) throw new Error('denied')
  return parseRunPlan(await deletionRequest(ctx, 'preview', { kind: runKind, id: id.parse(target) }), target)
}
export async function removeRun(ctx: TemplateContext, action: TemplateAttempt | TemplateReceipt) {
  if (!mayDeleteRun(await templateAccess(ctx))) throw new Error('denied')
  return 'operation_id' in action
    ? resumeDeletion(ctx, action, runKind)
    : confirmDeletion(ctx, action, runKind)
}
