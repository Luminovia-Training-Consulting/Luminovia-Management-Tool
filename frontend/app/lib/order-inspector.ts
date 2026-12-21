import { z } from 'zod'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { meetingHref } from './agenda-command'
import { sessionRequest } from './order-request'
import { readAllocation, type Allocation } from './orders'

const id = z.uuid()
const instant = z.iso.datetime({ offset: true })
const lifecycle = z.object({
  class_name: z.string().nullish(),
  meeting_url: z.string().nullish(),
  dispatch_contact: z
    .object({ name: z.string(), email: z.string().nullable(), phone: z.string().nullable() })
    .nullish(),
  claims: z.array(
    z.object({
      id,
      lecturer_id: id,
      status: z.string(),
      events: z
        .array(z.object({ type: z.string(), created_at: instant, reason: z.string().nullable() }))
        .nullish(),
    }),
  ),
})
const status = z.enum(['pending', 'approved', 'rejected', 'withdrawn', 'superseded'])
const withdrawals = z.object({
  claims: z.array(
    z.object({ claim_id: id, starts_at: instant, can_withdraw: z.boolean(), requires_approval: z.boolean() }),
  ),
  items: z.array(
    z.object({
      id,
      claim_id: id,
      job_id: id,
      lecturer_id: id,
      status,
      reason: z.string(),
      review_reason: z.string().nullable(),
      created_at: instant,
    }),
  ),
})
const events: Record<string, string> = {
  confirmed: 'Auftrag bestätigt',
  cancelled: 'Auftrag storniert',
  substituted_out: 'Auftrag übergeben',
  substituted_in: 'Auftrag übernommen',
  emergency_day_released: 'Unterrichtstag freigegeben',
  assigned: 'Auftrag zugeteilt',
  claimed: 'Auftrag angenommen',
}
export const withdrawalLabels = {
  pending: 'In Prüfung',
  approved: 'Genehmigt',
  rejected: 'Abgelehnt',
  withdrawn: 'Zurückgezogen',
  superseded: 'Ersetzt',
}
export function orderContext(data: unknown, allocation: Allocation) {
  const value = lifecycle.parse(data)
  const own = value.claims.filter((row) => row.id === allocation.id)
  if (own.length !== 1 || own[0]?.lecturer_id !== allocation.lecturer_id || own[0]?.status !== 'confirmed')
    throw new Error('order_changed')
  return {
    group: value.class_name,
    meeting: meetingHref(value.meeting_url ?? ''),
    contact: value.dispatch_contact,
    events: (own[0].events ?? [])
      .map((event) => ({
        time: event.created_at,
        label: Object.hasOwn(events, event.type) ? events[event.type] : 'Auftrag aktualisiert',
        reason: event.reason,
      }))
      .sort((a, b) => Date.parse(b.time) - Date.parse(a.time)),
  }
}
export function orderWithdrawal(data: unknown, allocation: Allocation) {
  const value = withdrawals.parse(data)
  const own = value.claims.filter((row) => row.claim_id === allocation.id)
  if (own.length > 1) throw new Error('order_changed')
  const items = value.items.filter(
    (row) =>
      row.claim_id === allocation.id &&
      row.job_id === allocation.job_id &&
      row.lecturer_id === allocation.lecturer_id,
  )
  return {
    capability: own[0]?.can_withdraw && !items.some((item) => item.status === 'pending') ? own[0] : undefined,
    items,
  }
}
export type OrderContext = ReturnType<typeof orderContext>
export type Withdrawal = ReturnType<typeof orderWithdrawal>
export type OrderActor = { client: SupabaseClient; session: Session; signal: AbortSignal }
export async function inspectOrder(ctx: OrderActor, allocation: Allocation) {
  if (ctx.session.user.id !== allocation.lecturer_id) throw new Error('order_changed')
  const { client, session, signal } = ctx
  const args = { p_job_id: allocation.job_id }
  const [context, withdrawal] = await Promise.all([
    sessionRequest(client, session, 'job_lifecycle', args, signal)
      .then((data) => orderContext(data, allocation))
      .catch(() => undefined),
    sessionRequest(client, session, 'assignment_withdrawals', args, signal)
      .then((data) => orderWithdrawal(data, allocation))
      .catch(() => undefined),
  ])
  signal.throwIfAborted()
  return { context, withdrawal }
}
export function validReason(reason: string, required: boolean) {
  const text = reason.trim()
  return (!required && !text) || (!text.includes('\0') && [...text].length >= 5 && [...text].length <= 1000)
}
export async function requestWithdrawal(
  ctx: OrderActor,
  allocation: Allocation,
  shown: NonNullable<Withdrawal['capability']>,
  reason: string,
  key: string,
) {
  const { client, session, signal } = ctx
  if (
    !shown.can_withdraw ||
    shown.claim_id !== allocation.id ||
    allocation.lecturer_id !== session.user.id ||
    !validReason(reason, shown.requires_approval)
  )
    throw new Error('order_changed')
  const current = await readAllocation(client, session, allocation.job_id, signal)
  if (current.id !== allocation.id) throw new Error('order_changed')
  const { capability } = orderWithdrawal(
    await sessionRequest(client, session, 'assignment_withdrawals', { p_job_id: allocation.job_id }, signal),
    current,
  )
  if (
    !capability ||
    capability.requires_approval !== shown.requires_approval ||
    capability.starts_at !== shown.starts_at
  )
    throw new Error('order_changed')
  return z
    .object({ id, status })
    .parse(
      await sessionRequest(
        client,
        session,
        'request_assignment_withdrawal',
        { p_claim_id: current.id, p_reason: reason.trim(), p_request_id: id.parse(key) },
        signal,
      ),
    )
}
