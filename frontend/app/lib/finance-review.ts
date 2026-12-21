import { z } from 'zod'
import { financeCurrencies } from './finance'
import { financeGuard } from './finance-actions'
import { sessionRequest } from './order-request'
import type { RequestContext, ScopedRpc } from './scoped-rpc'
import type { Retry } from './request-key'
import {
  invoiceExceptionOptionsSchema,
  financePendingInvoiceExceptionsSchema,
} from '../../shared/finance/invoice-exception-schema'
import { parseInvoiceAmountCents } from '../../shared/finance/invoice-input'

const uuid = z.uuid()
const instant = z.iso.datetime({ offset: true })
const base = z.object({
  claim_id: uuid,
  job_id: uuid,
  title: z.string(),
  reason: z.enum(['cancelled', 'partial_delivery', 'schedule_mismatch']),
  scheduled_end: instant.nullable(),
})
const candidate = base.extend({
  claim_status: z.enum(['confirmed', 'cancelled']),
  review_status: z.enum(['pending', 'resolved']).nullable(),
  requested_at: instant.nullable(),
  resolution_note: z.string().nullable(),
})
const staff = base.extend({
  id: uuid,
  lecturer_id: uuid,
  lecturer_name: z.string(),
  requested_at: instant,
  accepted_total: z.number(),
  currency: z.enum(financeCurrencies),
})
const company = z.object({
  claim_id: uuid,
  job_id: uuid,
  job_title: z.string(),
  lecturer_name: z.string(),
  requested_at: instant,
  invoices: z.array(z.object({ number: z.string(), status: z.string() })),
})
export type ReviewTab = 'personal' | 'staff' | 'company' | 'approved'
export type ExceptionOptions = z.infer<typeof invoiceExceptionOptionsSchema>
export type Decision = {
  action: 'resolve' | 'approve' | 'revoke' | 'company' | 'request'
  id: string
  note: string
  amount: string
  due: string
  contract: string
}
export const reviewReasons = {
  cancelled: 'Stornierung',
  partial_delivery: 'Teilleistung',
  schedule_mismatch: 'Abweichender Terminplan',
}
export function companyResolved(item: z.infer<typeof company>) {
  return item.invoices.every((row) => ['cancelled', 'rejected'].includes(row.status))
}
export async function financeReviews(ctx: RequestContext, rpc: ScopedRpc, tab: ReviewTab, linked?: unknown) {
  const id = linked === undefined ? undefined : uuid.parse(linked)
  if (id && tab !== 'staff') throw new Error('denied')
  await financeGuard(ctx, tab === 'personal' ? 'personal' : 'staff', tab === 'personal')
  if (tab === 'personal')
    return { tab, rows: z.array(candidate).parse(await rpc('my_invoice_review_candidates', {})) } as const
  if (tab === 'company')
    return { tab, rows: z.array(company).parse(await rpc('company_invoice_reviews', {})) } as const
  if (tab === 'approved')
    return {
      tab,
      rows: financePendingInvoiceExceptionsSchema.parse(await rpc('finance_pending_invoice_exceptions', {})),
    } as const
  const rows = z
    .array(staff)
    .parse(await sessionRequest(ctx.client, ctx.session, 'invoice_review_cases', {}, ctx.signal, id))
  if (id && (rows.length > 1 || rows.some((item) => item.id !== id))) throw new Error('denied')
  return { tab, rows } as const
}
export type ReviewQueue = Awaited<ReturnType<typeof financeReviews>>
export async function reviewTerms(rpc: ScopedRpc, id: string) {
  return invoiceExceptionOptionsSchema.parse(
    await rpc('invoice_exception_options', { p_request_id: uuid.parse(id) }),
  )
}
const validNote = z.string().trim().min(10).max(1000)
export function approvalPayload(terms: ExceptionOptions, d: Decision) {
  const cents = parseInvoiceAmountCents(d.amount)
  if (
    !terms.can_approve ||
    terms.active ||
    !terms.contracts.some((row) => row.id === d.contract) ||
    !cents ||
    cents > Math.round(terms.maximum_amount * 100)
  )
    throw new Error('invalid')
  return {
    p_request_id: uuid.parse(d.id),
    p_contract_id: d.contract,
    p_amount: cents / 100,
    p_due_on: z.iso.date().parse(d.due),
    p_note: validNote.parse(d.note),
  }
}
export async function saveReview(
  rpc: ScopedRpc,
  q: ReviewQueue,
  d: Decision,
  key: Retry,
  terms?: ExceptionOptions,
) {
  const id = uuid.parse(d.id)
  if (q.tab === 'personal') {
    if (d.action !== 'request' || !q.rows.some((r) => r.claim_id === id && r.review_status === null))
      throw new Error('denied')
    uuid.parse(await rpc('request_invoice_review', { p_claim_id: id, p_request_id: key([d.action, id]) }))
    return
  }
  const p_note = validNote.parse(d.note)
  if (q.tab === 'company') {
    if (d.action !== 'company' || !q.rows.some((row) => row.claim_id === id && companyResolved(row)))
      throw new Error('denied')
    await rpc('resolve_company_invoice_rejection', { p_claim: id, p_note })
    return
  }
  const review = q.tab === 'staff' ? q.rows.find((r) => r.id === id) : undefined
  if (review && d.action === 'resolve') {
    await rpc('resolve_invoice_review_request', { p_request_id: id, p_note })
    return
  }
  if (!terms || (!review && !(q.tab === 'approved' && q.rows.some((row) => row.request_id === id))))
    throw new Error('denied')
  if (d.action === 'revoke' && terms.active) {
    const latest = await reviewTerms(rpc, id)
    if (latest.active?.id !== terms.active.id) throw new Error('stale')
    await rpc('revoke_invoice_exception', { p_exception_id: terms.active.id, p_note })
    return
  }
  if (!review || review.reason === 'schedule_mismatch' || d.action !== 'approve') throw new Error('denied')
  const args = approvalPayload(terms, d)
  const fresh = await reviewTerms(rpc, id)
  if (fresh.currency !== terms.currency) throw new Error('stale')
  approvalPayload(fresh, d)
  uuid.parse(await rpc('approve_invoice_exception', args))
}
