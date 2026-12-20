import { z } from 'zod'
import { assertCurrent } from './portal-setup'
import { linkedRuns, type CourseTemplate, type TemplateContext } from './template-library'

const kind = 'course_template'
const id = z.uuid()
const count = z.int().nonnegative()
const capability = z.object({ can_admin: z.boolean(), kinds: z.array(z.string()) })
const receipt = z.object({
  operation_id: id,
  kind: z.string(),
  id,
  status: z.enum(['pending', 'failed', 'completed']),
})
const plan = z.object({
  plan_id: id,
  id,
  kind: z.literal(kind),
  label: z.string(),
  expires_at: z.iso.datetime({ offset: true }),
  can_confirm: z.boolean(),
  blockers: z.array(z.object({ kind: z.string(), count })),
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

export function mayReview(access: TemplateAccess | undefined, row: CourseTemplate) {
  return (
    !!access?.kinds.includes(kind) &&
    (access.can_admin ||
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
  const checked = parseTemplatePlan(review, target)
  if (!checked.can_confirm || checked.blockers.length || !acknowledged || text !== 'DELETE')
    throw new Error('confirmation_required')
  if (Date.parse(checked.expires_at) <= Date.now()) throw new Error('review_expired')
  return { target, plan_id: checked.plan_id, request_id: crypto.randomUUID() }
}

export function templateReceipt(data: unknown, target: string, operation?: string) {
  const result = receipt.parse(data)
  if (result.kind !== kind || result.id !== target || (operation && result.operation_id !== operation))
    throw new Error('receipt_mismatch')
  return result
}

export function pendingTemplates(data: unknown) {
  return z
    .object({ items: z.array(receipt) })
    .parse(data)
    .items.filter((item) => item.kind === kind && item.status !== 'completed')
}

export function templateFailure(error: unknown) {
  const code = error instanceof Error ? error.message : ''
  const status = (error as { context?: { status?: number } } | null)?.context?.status
  if (status === 401 || code === 'session_changed') return 'session'
  if (status === 403 || code === 'denied' || (error as { code?: string } | null)?.code === '42501')
    return 'denied'
  if (status === 409 || status === 400 || code === 'review_expired') return 'changed'
  return 'unavailable'
}

async function request(
  { client, session, signal }: TemplateContext,
  path: string,
  body?: Record<string, string>,
) {
  await assertCurrent(client, session)
  signal.throwIfAborted()
  const { data, error } = await client.functions.invoke('accounts/v1/deletions/' + path, {
    method: body ? 'POST' : 'GET',
    body,
    signal,
    headers: { Authorization: 'Bearer ' + session.access_token },
  })
  signal.throwIfAborted()
  if (error) throw error
  await assertCurrent(client, session)
  signal.throwIfAborted()
  return data
}

export async function templateAccess(ctx: TemplateContext) {
  return capability.parse(await request(ctx, 'access'))
}
export async function templateOperations(ctx: TemplateContext) {
  return pendingTemplates(await request(ctx, 'operations'))
}
export async function reviewTemplate(ctx: TemplateContext, row: CourseTemplate) {
  if (!mayReview(await templateAccess(ctx), row)) throw new Error('denied')
  const linked = await linkedRuns(ctx, row.id)
  if (linked.length) return { linked }
  const data = await request(ctx, 'preview', { kind, id: id.parse(row.id) })
  return { linked, plan: parseTemplatePlan(data, row.id) }
}

// Reusing the exact plan and request ID is the only safe retry after a lost response.
export async function confirmTemplate(ctx: TemplateContext, attempt: TemplateAttempt) {
  const data = await request(ctx, 'confirm', {
    plan_id: id.parse(attempt.plan_id),
    request_id: id.parse(attempt.request_id),
    confirmation: 'DELETE',
  })
  return templateReceipt(data, attempt.target)
}

export async function resumeTemplate(ctx: TemplateContext, previous: TemplateReceipt) {
  const current = templateReceipt(previous, previous.id)
  if (current.status === 'completed') throw new Error('already_completed')
  const data = await request(ctx, 'operations/' + current.operation_id, {})
  return templateReceipt(data, current.id, current.operation_id)
}
