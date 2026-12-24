import { z } from 'zod'
import { instant, uuid as id } from '../../shared/wire/zod-primitives'
import { financeCurrencies, type FinanceMode, type FinanceInvoice } from './finance'
const timestamp = instant.or(z.literal('infinity')).or(z.literal('-infinity'))
const earning = z.object({
  claim_id: id,
  invoice_id: id.nullish(),
  job_id: id,
  lecturer_id: id,
  title: z.string(),
  lecturer_name: z.string(),
  currency: z.enum(financeCurrencies),
  total_amount: z.number(),
  stage: z.enum(['expected', 'review', 'completed', 'invoiced', 'paid']),
  invoice_eligible_at: timestamp.nullable(),
  invoice_review_required: z.boolean(),
  invoice_review_status: z.enum(['pending', 'resolved']).nullable(),
  invoice_review_note: z.string().nullable(),
})
export type Earning = z.infer<typeof earning>
export const earningStatus = {
  expected: 'Erwartet',
  review: 'In Prüfung',
  completed: 'Durchgeführt',
  invoiced: 'In Rechnung gestellt',
  paid: 'Bezahlt',
}
export function earningRequest(mode: FinanceMode, claim?: unknown) {
  return { p_all: mode === 'staff', ...(claim === undefined ? {} : { p_claim_id: id.parse(claim) }) }
}
export function parseEarnings(data: unknown, actor: string, mode: FinanceMode, claim?: unknown) {
  const rows = z.array(earning).parse(data)
  const seen = new Set<string>()
  for (const row of rows) {
    if (
      (mode === 'personal' && row.lecturer_id !== actor) ||
      (claim !== undefined && row.claim_id !== claim) ||
      seen.has(row.claim_id)
    )
      throw new Error('earning_mismatch')
    seen.add(row.claim_id)
  }
  return rows
}
const payment = z.object({
  id,
  amount: z.number().positive(),
  currency: z.enum(financeCurrencies),
  paid_at: timestamp,
  reference: z.string().max(200),
  voided_at: timestamp.nullable(),
  void_reason: z.string().nullable(),
})
export type Payment = z.infer<typeof payment>
export function parsePayments(data: unknown, invoice: FinanceInvoice) {
  const rows = z.array(payment).parse(data)
  if (
    rows.some((item) => item.currency !== invoice.currency) ||
    new Set(rows.map((item) => item.id)).size !== rows.length
  )
    throw new Error('payment_mismatch')
  return rows
}
export function financeTime(value: string) {
  return value === 'infinity' || value === '-infinity'
    ? 'Unbefristet'
    : new Date(value).toLocaleDateString('de-DE', { dateStyle: 'medium' })
}
