import { z } from 'zod'
import type { ScopedRpc } from './scoped-rpc'
import type { Retry } from './request-key'
import { jobEditReceiptSchema, jobEditSnapshotSchema } from '../../shared/jobs/job-edit'
import { parseInvoiceAmountCents } from '../../shared/finance/invoice-input'
import { currencyCodes } from '../../shared/courses/currencies'
const positive = z.number().positive().max(9999999999.99)
const cap = z.object({ amount: positive, total_amount: positive, currency: z.enum(currencyCodes) })
export async function splitSnapshot(rpc: ScopedRpc, job: string, claim: string) {
  const row = jobEditSnapshotSchema.parse(
    await rpc('job_direct_edit_snapshot', { p_job_id: z.uuid().parse(job) }),
  )
  if (!row.can_edit_compensation || row.job_id !== job || row.assignment_id !== z.uuid().parse(claim))
    throw new Error('denied')
  const gross = cap.parse(
    row.compensation_cap ?? {
      amount: row.fields.gross_amount,
      total_amount: row.fields.gross_total_amount,
      currency: row.fields.currency,
    },
  )
  const netRate = positive.parse(row.fields.amount),
    netTotal = positive.parse(row.fields.total_amount)
  const fixed =
    z.enum(['fixed_total', 'per_day', 'per_hour', 'per_teaching_unit']).parse(row.fields.rate_unit) ===
    'fixed_total'
  return { job, claim, version: row.version, gross, fixed, netRate, netTotal }
}
type Snapshot = Awaited<ReturnType<typeof splitSnapshot>>
export type SplitDraft = {
  mode: 'net' | 'percent' | 'fixed'
  rate: string
  total: string
  share: string
  reason: string
}
export function splitAdjustment(snapshot: Snapshot, d: SplitDraft) {
  const { gross, fixed } = snapshot
  const rate = Math.round(gross.amount * 100),
    total = Math.round(gross.total_amount * 100)
  let amount = parseInvoiceAmountCents(d.rate),
    value = parseInvoiceAmountCents(d.total)
  if (d.mode !== 'net') {
    const share = parseInvoiceAmountCents(d.share)
    if (share === null) return
    if (d.mode === 'percent') {
      if (share >= 10000) return
      const retained = (n: number) => n - Number((BigInt(n) * BigInt(share) + 5000n) / 10000n)
      value = retained(total)
      amount = retained(rate)
    } else {
      if (share >= total) return
      value = total - share
      amount = Number((BigInt(rate) * BigInt(value) * 2n + BigInt(total)) / (2n * BigInt(total)))
    }
  }
  if (fixed) amount = value
  if (!amount || !value || amount > rate || value > total) return
  return { amount: amount / 100, total_amount: value / 100 }
}
export async function saveSplit(rpc: ScopedRpc, snapshot: Snapshot, d: SplitDraft, key: Retry) {
  const payload = splitAdjustment(snapshot, d)
  if (!payload || (payload.amount === snapshot.netRate && payload.total_amount === snapshot.netTotal))
    throw new Error('invalid')
  const args = {
    p_job_id: snapshot.job,
    p_expected_version: snapshot.version,
    p_payload: payload,
    p_reason: z.string().trim().min(5).max(2000).parse(d.reason),
  }
  const receipt = jobEditReceiptSchema.parse(
    await rpc('apply_job_direct_edit', { ...args, p_request_id: key(args) }),
  )
  if (
    receipt.job_id !== snapshot.job ||
    receipt.assignment_id !== snapshot.claim ||
    receipt.version <= snapshot.version
  )
    throw new Error('stale')
}
