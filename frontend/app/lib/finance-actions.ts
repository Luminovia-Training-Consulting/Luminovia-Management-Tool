import { parseInvoiceLabels } from '../../shared/finance/invoice-input'
import type { Attempt } from './request-key'
export { requestKey, type Attempt } from './request-key'
import { z } from 'zod'
import type { Session, SupabaseClient } from '@supabase/supabase-js'
import { financeModes, linkedInvoice, type FinanceMode, type FinanceInvoice } from './finance'
import { parsePayments, type Payment, parseEarnings, type Earning } from './finance-details'
import { instant } from './agenda-command'
import { sessionRequest } from './order-request'

export type FinanceContext = {
  client: SupabaseClient
  session: Session
  permissions: readonly string[]
  signal: AbortSignal
}
export type InvoiceDraft = { number: string; issued: string; due: string; claims: string[] }
export type InvoicePDF = { version: string; owner: string; name: string }
const denied = () => Object.assign(new Error('invoice_denied'), { code: '42501' })
export async function financeGuard(ctx: FinanceContext, mode: FinanceMode, submit = false) {
  const { client, session, permissions, signal } = ctx
  const [roles, access] = await Promise.all([
    sessionRequest(
      client,
      session,
      'session_directory',
      { p_lookup: 'roles', user: session.user.id },
      signal,
    ),
    sessionRequest(client, session, 'commercial_access', {}, signal),
  ])
  const canSubmitInvoice =
    typeof access === 'object' &&
    access !== null &&
    'can_submit_invoice' in access &&
    access.can_submit_invoice === true
  if (!financeModes(roles, access, permissions).includes(mode) || (submit && !canSubmitInvoice))
    throw denied()
}
export function readyInvoices(rows: Earning[], series: unknown, actor: string, now = Date.now()) {
  const blocked = new Set(
    z
      .array(z.object({ claim_id: z.uuid() }))
      .parse(series)
      .map((item) => item.claim_id),
  )
  return rows.filter(
    (item) =>
      item.lecturer_id === actor &&
      item.invoice_id === null &&
      item.total_amount > 0 &&
      !item.invoice_review_required &&
      item.invoice_eligible_at !== null &&
      Date.parse(item.invoice_eligible_at) <= now &&
      !blocked.has(item.claim_id),
  )
}
export async function invoiceChoices(ctx: FinanceContext) {
  const { client, session, signal } = ctx
  await financeGuard(ctx, 'personal', true)
  const [rows, series] = await Promise.all([
    sessionRequest(client, session, 'finance_earnings_snapshot', { p_all: false, p_claim_id: null }, signal),
    sessionRequest(client, session, 'invoice_series_records', { p_all: false }, signal),
  ])
  return readyInvoices(parseEarnings(rows, session.user.id, 'personal'), series, session.user.id)
}
export function dueDate(issued: string, due: string) {
  if (!z.iso.date().safeParse(issued).success || issued.startsWith('0000')) return ''
  const date = due || new Date(Date.parse(issued) + 30 * 86400000).toISOString().slice(0, 10)
  return z.iso.date().safeParse(date).success && date >= issued ? date : ''
}
export function invoiceQuote(rows: Earning[], claims: string[]) {
  const ids = new Set(claims)
  const selected = rows.filter((item) => ids.has(item.claim_id))
  const first = selected[0]
  if (
    !first ||
    ids.size !== claims.length ||
    selected.length !== claims.length ||
    claims.length > 50 ||
    selected.some((item) => item.currency !== first.currency)
  )
    return null
  const cents = selected.reduce((sum, row) => sum + Math.round(row.total_amount * 100), 0)
  if (!Number.isSafeInteger(cents) || cents < 1) return null
  return {
    currency: first.currency,
    total: cents / 100,
    signature: JSON.stringify(
      selected
        .map((row) => [row.claim_id, row.title, row.total_amount, row.currency])
        .sort(([a], [b]) => String(a).localeCompare(String(b))),
    ),
  }
}
export function submission(draft: InvoiceDraft, pdf: InvoicePDF, actor: string) {
  const due = dueDate(draft.issued, draft.due)
  if (!due || pdf.owner !== actor || new Set(draft.claims).size !== draft.claims.length)
    throw new Error('invoice_invalid')
  return {
    p_number: z
      .string()
      .trim()
      .min(1)
      .max(80)
      .regex(/^[^\0]+$/)
      .parse(draft.number),
    p_document_version_id: z.uuid().parse(pdf.version),
    p_issued_on: draft.issued,
    p_due_on: due,
    p_claim_ids: z.array(z.uuid()).min(1).max(50).parse(draft.claims).sort(),
  }
}
export async function submitInvoice(
  ctx: FinanceContext,
  draft: InvoiceDraft,
  pdf: InvoicePDF,
  reviewed: Earning[],
  attempt: Attempt,
) {
  const { client, session, signal } = ctx
  const args = submission(draft, pdf, session.user.id)
  const snapshot = invoiceQuote(reviewed, draft.claims)
  if (!snapshot || JSON.stringify(args) !== attempt.signature) throw new Error('invoice_invalid')
  const current = await invoiceChoices(ctx)
  if (invoiceQuote(current, draft.claims)?.signature !== snapshot.signature)
    throw new Error('invoice_changed')
  const data = await sessionRequest(
    client,
    session,
    'submit_invoice',
    { ...args, p_client_id: z.uuid().parse(attempt.key) },
    signal,
  )
  return z.uuid().parse(data)
}
export async function currentInvoice(ctx: FinanceContext, mode: FinanceMode, id: string) {
  const { client, session, signal } = ctx
  await financeGuard(ctx, mode)
  const rows = await sessionRequest(
    client,
    session,
    'invoice_record',
    { p_all: mode === 'staff', p_invoice_id: z.uuid().parse(id) },
    signal,
  )
  const [record] = linkedInvoice(rows, session.user.id, mode, id)
  if (!record || !record.document_version_id || !record.document_id) throw new Error('invoice_missing')
  return record
}
export function reviewRequest(record: FinanceInvoice, status: string, note: string) {
  if (record.status === 'paid' || record.paid_amount !== 0 || !record.document_version_id)
    throw new Error('invoice_locked')
  return {
    p_invoice_id: z.uuid().parse(record.id),
    p_status: z.enum(['approved', 'rejected', 'cancelled']).parse(status),
    p_note: z
      .string()
      .trim()
      .max(2000)
      .regex(/^[^\0]*$/)
      .parse(note),
  }
}
function invoiceRevision(invoice: FinanceInvoice) {
  return JSON.stringify([
    invoice.id,
    invoice.user_id,
    invoice.user_name,
    invoice.number,
    invoice.issued_on,
    invoice.due_on,
    invoice.created_at,
    invoice.currency,
    invoice.total_amount,
    invoice.paid_amount,
    invoice.status,
    invoice.document_id,
    invoice.document_version_id,
    invoice.claim_ids,
    invoice.note,
    invoice.labels,
  ])
}
export async function reviewInvoice(
  ctx: FinanceContext,
  record: FinanceInvoice,
  status: string,
  note: string,
) {
  const args = reviewRequest(record, status, note)
  const latest = await currentInvoice(ctx, 'staff', record.id)
  if (invoiceRevision(record) !== invoiceRevision(latest)) throw new Error('invoice_changed')
  const data = await sessionRequest(ctx.client, ctx.session, 'review_invoice', args, ctx.signal)
  if (data !== null) throw new Error('invoice_unconfirmed')
}
export function paymentRequest(record: FinanceInvoice, amount: string, paidAt: string, reference: string) {
  let paymentInstant: string
  try {
    paymentInstant = paidAt.length === 16 ? instant(paidAt) : z.iso.datetime({ offset: true }).parse(paidAt)
  } catch {
    throw new Error('payment_invalid')
  }
  const value = amount.trim().replace(',', '.')
  const cents = Math.round(Number(value) * 100)
  const open = Math.round(record.total_amount * 100) - Math.round(record.paid_amount * 100)
  if (
    record.status !== 'approved' ||
    !/^\d{1,10}(?:\.\d{1,2})?$/.test(value) ||
    cents < 1 ||
    cents > open ||
    !Number.isFinite(Date.parse(paymentInstant)) ||
    Date.parse(paymentInstant) > Date.now() + 300000
  )
    throw new Error('payment_invalid')
  return {
    p_invoice_id: z.uuid().parse(record.id),
    p_amount: cents / 100,
    p_paid_at: new Date(paymentInstant).toISOString(),
    p_reference: z
      .string()
      .trim()
      .max(200)
      .regex(/^[^\0]*$/)
      .parse(reference),
  }
}
export async function recordPayment(
  ctx: FinanceContext,
  invoice: FinanceInvoice,
  amount: string,
  paidAt: string,
  reference: string,
  attempt: Attempt,
) {
  const args = paymentRequest(invoice, amount, paidAt, reference)
  if (JSON.stringify(args) !== attempt.signature) throw new Error('payment_invalid')
  const latest = await currentInvoice(ctx, 'staff', invoice.id)
  if (invoiceRevision(invoice) !== invoiceRevision(latest)) throw new Error('invoice_changed')
  return z
    .uuid()
    .parse(
      await sessionRequest(
        ctx.client,
        ctx.session,
        'record_invoice_payment',
        { ...args, p_client_id: z.uuid().parse(attempt.key) },
        ctx.signal,
      ),
    )
}

export async function voidPayment(
  ctx: FinanceContext,
  invoice: FinanceInvoice,
  payment: Payment,
  reason: string,
) {
  const p_reason = z
    .string()
    .trim()
    .min(1)
    .max(2000)
    .regex(/^[^\0]+$/)
    .parse(reason)
  if (payment.voided_at !== null || payment.currency !== invoice.currency) throw new Error('payment_invalid')
  const latest = await currentInvoice(ctx, 'staff', invoice.id)
  const rows = parsePayments(
    await sessionRequest(
      ctx.client,
      ctx.session,
      'invoice_payments',
      { p_invoice_id: latest.id },
      ctx.signal,
    ),
    latest,
  )
  const current = rows.find((item) => item.id === payment.id)
  if (
    !current ||
    current.voided_at !== null ||
    current.paid_at !== payment.paid_at ||
    current.reference !== payment.reference ||
    current.amount !== payment.amount
  )
    throw new Error('invoice_changed')
  const result = await sessionRequest(
    ctx.client,
    ctx.session,
    'void_invoice_payment',
    { p_payment_id: current.id, p_reason },
    ctx.signal,
  )
  if (result !== null) throw new Error('invoice_unconfirmed')
}

export async function saveLabels(
  ctx: FinanceContext,
  mode: FinanceMode,
  record: FinanceInvoice,
  value: string,
) {
  const labels = parseInvoiceLabels(value)
  const latest = await currentInvoice(ctx, mode, record.id)
  if (invoiceRevision(record) !== invoiceRevision(latest)) throw new Error('invoice_changed')
  await sessionRequest(
    ctx.client,
    ctx.session,
    'set_invoice_labels',
    { p_invoice_id: record.id, p_labels: labels },
    ctx.signal,
  )
}

/** Runs async work across items with bounded concurrency while respecting AbortSignal. */
export async function runBounded<T>(
  items: readonly T[],
  concurrency: number,
  worker: (item: T) => Promise<void>,
  signal?: AbortSignal,
): Promise<void> {
  if (!items.length) return
  const limit = Math.max(1, Math.min(Math.floor(concurrency), items.length))
  let nextIndex = 0
  const runners = Array.from({ length: limit }, async () => {
    while (nextIndex < items.length) {
      if (signal?.aborted) return
      const index = nextIndex++
      await worker(items[index]!)
    }
  })
  await Promise.all(runners)
}

async function verifiedInvoiceRecord(ctx: FinanceContext, mode: FinanceMode, id: string) {
  const rows = await sessionRequest(
    ctx.client,
    ctx.session,
    'invoice_record',
    { p_all: mode === 'staff', p_invoice_id: z.uuid().parse(id) },
    ctx.signal,
  )
  const [record] = linkedInvoice(rows, ctx.session.user.id, mode, id)
  if (!record || !record.document_version_id || !record.document_id) throw new Error('invoice_missing')
  return record
}

/** Reviews multiple invoices with a single upfront financeGuard check and bounded concurrency. */
export async function reviewInvoicesBatch(
  ctx: FinanceContext,
  targets: readonly FinanceInvoice[],
  status: 'approved' | 'rejected' | 'cancelled',
  note: string,
  concurrency = 4,
): Promise<{ okCount: number; failedNumbers: string[] }> {
  if (!targets.length) return { okCount: 0, failedNumbers: [] }
  await financeGuard(ctx, 'staff')
  let okCount = 0
  const failedNumbers: string[] = []
  await runBounded(
    targets,
    concurrency,
    async (record) => {
      try {
        const args = reviewRequest(record, status, note)
        const latest = await verifiedInvoiceRecord(ctx, 'staff', record.id)
        if (invoiceRevision(record) !== invoiceRevision(latest)) throw new Error('invoice_changed')
        const data = await sessionRequest(ctx.client, ctx.session, 'review_invoice', args, ctx.signal)
        if (data !== null) throw new Error('invoice_unconfirmed')
        okCount++
      } catch {
        failedNumbers.push(record.number)
      }
    },
    ctx.signal,
  )
  return { okCount, failedNumbers }
}

/** Updates labels on multiple invoices with a single upfront financeGuard check and bounded concurrency. */
export async function saveLabelsBatch(
  ctx: FinanceContext,
  mode: FinanceMode,
  targets: readonly FinanceInvoice[],
  value: string,
  concurrency = 4,
): Promise<{ okCount: number; failedNumbers: string[] }> {
  if (!targets.length) return { okCount: 0, failedNumbers: [] }
  const labels = parseInvoiceLabels(value)
  await financeGuard(ctx, mode)
  let okCount = 0
  const failedNumbers: string[] = []
  await runBounded(
    targets,
    concurrency,
    async (record) => {
      try {
        const latest = await verifiedInvoiceRecord(ctx, mode, record.id)
        if (invoiceRevision(record) !== invoiceRevision(latest)) throw new Error('invoice_changed')
        await sessionRequest(
          ctx.client,
          ctx.session,
          'set_invoice_labels',
          { p_invoice_id: record.id, p_labels: labels },
          ctx.signal,
        )
        okCount++
      } catch {
        failedNumbers.push(record.number)
      }
    },
    ctx.signal,
  )
  return { okCount, failedNumbers }
}

/** Records remaining full payments across multiple approved invoices with one financeGuard check and bounded concurrency. */
export async function recordPaymentsBatch(
  ctx: FinanceContext,
  targets: readonly FinanceInvoice[],
  paidAt: string,
  reference: string,
  resolveAmount: (invoice: FinanceInvoice) => string | null,
  makeAttempt: (args: ReturnType<typeof paymentRequest>) => Attempt,
  concurrency = 4,
): Promise<{ okCount: number; failedNumbers: string[] }> {
  if (!targets.length) return { okCount: 0, failedNumbers: [] }
  await financeGuard(ctx, 'staff')
  let okCount = 0
  const failedNumbers: string[] = []
  await runBounded(
    targets,
    concurrency,
    async (record) => {
      const amount = resolveAmount(record)
      if (!amount) return
      try {
        const args = paymentRequest(record, amount, paidAt, reference)
        const attempt = makeAttempt(args)
        if (JSON.stringify(args) !== attempt.signature) throw new Error('payment_invalid')
        const latest = await verifiedInvoiceRecord(ctx, 'staff', record.id)
        if (invoiceRevision(record) !== invoiceRevision(latest)) throw new Error('invoice_changed')
        z.uuid().parse(
          await sessionRequest(
            ctx.client,
            ctx.session,
            'record_invoice_payment',
            { ...args, p_client_id: z.uuid().parse(attempt.key) },
            ctx.signal,
          ),
        )
        okCount++
      } catch {
        failedNumbers.push(record.number)
      }
    },
    ctx.signal,
  )
  return { okCount, failedNumbers }
}
