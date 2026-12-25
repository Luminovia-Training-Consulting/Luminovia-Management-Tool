import { z } from 'zod'
import { safeRandomUuid } from './random-uuid'

export const deliveryOutcomes = ['completed', 'partial', 'interrupted', 'cancelled'] as const
export const deliveryScopes = ['own', 'management', 'customer'] as const
export const deliveryReviewActions = ['confirm', 'dispute', 'request_correction'] as const
const deliveryStatuses = [
  'missing',
  'draft',
  'submitted',
  'confirmed',
  'disputed',
  'correction_requested',
] as const

const time = z.iso.datetime({ offset: true })
export const deliveryDraftSchema = z.strictObject({
  outcome: z.enum(deliveryOutcomes),
  actual_start: time.nullable(),
  actual_end: time.nullable(),
  time_zone: z.string(),
  notes: z.string().max(4000),
  correction_reason: z.string().max(1000),
})
const submission = deliveryDraftSchema.extend({
  id: z.uuid(),
  revision: z.number().int().positive(),
  created_at: time,
  notes: deliveryDraftSchema.shape.notes.nullable(),
  correction_reason: deliveryDraftSchema.shape.correction_reason.nullable(),
})
export const deliverySessionSchema = z.object({
  session_id: z.uuid(),
  claim_id: z.uuid(),
  job_id: z.uuid(),
  course_run_id: z.uuid().nullable(),
  title: z.string(),
  lecturer_name: z.string(),
  scheduled_start: time,
  scheduled_end: time,
  time_zone: z.string(),
  status: z.enum(deliveryStatuses),
  version: z.number().int().nonnegative(),
  scheduled_minutes: z.number(),
  actual_minutes: z.number(),
  draft: z.union([deliveryDraftSchema, z.strictObject({})]).nullable(),
  submission: submission.nullable(),
  invoice_id: z.uuid().nullable(),
  can_edit: z.boolean(),
  can_review: z.boolean(),
  can_customer_confirm: z.boolean(),
  customer_confirmed: z.boolean(),
})
export const deliveryPageSchema = z.object({
  items: z.array(deliverySessionSchema),
  has_more: z.boolean(),
})
export const deliveryHistorySchema = z.object({
  submissions: z.array(submission.extend({ scheduled_start: time, scheduled_end: time })),
  events: z.array(
    z.object({
      id: z.uuid(),
      submission_id: z.uuid().nullable(),
      action: z.enum(['submitted', 'confirmed', 'disputed', 'correction_requested', 'customer_confirmed']),
      created_at: time,
      note: z.string().nullable(),
    }),
  ),
})

export type DeliverySession = z.infer<typeof deliverySessionSchema>
export type DeliveryDraft = z.infer<typeof deliveryDraftSchema>
export type DeliveryScope = (typeof deliveryScopes)[number]
export type DeliveryReviewAction = (typeof deliveryReviewActions)[number]

import { courseRpc } from './course-request'
import type { TemplateContext } from './template-library'
import { changedTime, localTime } from './course-clock'
export const states = {
  missing: 'Ausstehend',
  draft: 'Entwurf',
  submitted: 'Eingereicht',
  confirmed: 'Bestätigt',
  disputed: 'Beanstandet',
  correction_requested: 'Korrektur angefordert',
  customer_confirmed: 'Von der Firma bestätigt',
}
export const outcomes = {
  completed: 'Durchgeführt',
  partial: 'Teilweise durchgeführt',
  interrupted: 'Abgebrochen',
  cancelled: 'Ausgefallen',
}
export type DeliveryAction =
  | { kind: 'draft'; draft: DeliveryDraft }
  | { kind: 'submit' | 'customer_confirm' }
  | { kind: DeliveryReviewAction; note: string }
export async function readEvidence(ctx: TemplateContext, id: string) {
  const args = { p_session_id: z.uuid().parse(id) }
  const [detail, events] = await Promise.all([
    courseRpc(ctx, 'delivery_session', args),
    courseRpc(ctx, 'delivery_history', args),
  ])
  const item = deliverySessionSchema.parse(detail)
  if (item.session_id !== id) throw new Error('mismatch')
  return { item, history: deliveryHistorySchema.parse(events) }
}
export function draftValues(item: DeliverySession) {
  const draft = item.draft && 'outcome' in item.draft ? item.draft : null
  const source = draft ?? item.submission
  return {
    outcome: source?.outcome ?? 'completed',
    notes: source?.notes ?? '',
    correction_reason: draft?.correction_reason ?? '',
    start: localTime(source ? source.actual_start : item.scheduled_start),
    end: localTime(source ? source.actual_end : item.scheduled_end),
  }
}
export function draftFor(item: DeliverySession, values: ReturnType<typeof draftValues>) {
  const source = item.draft && 'outcome' in item.draft ? item.draft : item.submission
  const cancelled = values.outcome === 'cancelled'
  const start = cancelled
    ? null
    : changedTime(values.start, source ? source.actual_start : item.scheduled_start)
  const end = cancelled ? null : changedTime(values.end, source ? source.actual_end : item.scheduled_end)
  return validateDraft(item, {
    actual_start: start,
    actual_end: end,
    time_zone: source?.time_zone ?? item.time_zone,
    outcome: values.outcome,
    notes: values.notes.trim(),
    correction_reason: values.correction_reason.trim(),
  })
}
function validateDraft(item: DeliverySession, input: DeliveryDraft) {
  const data = deliveryDraftSchema.parse(input)
  const { actual_start: start, actual_end: end, outcome } = data
  if (
    (outcome !== 'completed' && data.notes.trim().length < 5) ||
    (item.submission && data.correction_reason.trim().length < 5)
  )
    throw new Error('notes')
  if (
    outcome === 'cancelled'
      ? start || end
      : !start ||
        !end ||
        Date.parse(start) >= Date.parse(end) ||
        Date.parse(end) - Date.parse(start) > 86400000
  )
    throw new Error('time')
  return data
}
export async function recordEvidence(ctx: TemplateContext, item: DeliverySession, action: DeliveryAction) {
  const common = {
    p_session_id: item.session_id,
    p_expected_version: item.version,
    p_request_id: safeRandomUuid(),
  }
  let result: unknown
  if (action.kind === 'draft' && item.can_edit)
    result = await courseRpc(ctx, 'save_delivery_draft', {
      ...common,
      p_payload: validateDraft(item, action.draft),
    })
  else if (
    action.kind === 'submit' &&
    item.can_edit &&
    item.status === 'draft' &&
    item.draft &&
    'outcome' in item.draft
  )
    result = await courseRpc(ctx, 'submit_delivery', common)
  else if (
    action.kind === 'customer_confirm' &&
    item.can_customer_confirm &&
    !item.customer_confirmed &&
    item.status === 'confirmed'
  )
    result = await courseRpc(ctx, 'confirm_customer_delivery', common)
  else if (
    'note' in action &&
    item.can_review &&
    (action.kind === 'confirm'
      ? item.status === 'submitted'
      : ['confirmed', 'submitted', 'disputed'].includes(item.status))
  ) {
    const note = z
      .string()
      .trim()
      .min(action.kind === 'confirm' ? 0 : 5)
      .max(2000)
      .parse(action.note)
    result = await courseRpc(ctx, 'review_delivery', {
      ...common,
      p_action: z.enum(deliveryReviewActions).parse(action.kind),
      p_note: note,
    })
  } else throw new Error('denied')
  const saved = deliverySessionSchema.parse(result)
  if (saved.session_id !== item.session_id || saved.version !== item.version + 1)
    throw new Error('unconfirmed')
}
