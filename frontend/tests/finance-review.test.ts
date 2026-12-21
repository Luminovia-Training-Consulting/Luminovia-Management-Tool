import { describe, it, expect, vi } from 'vitest'
import {
  approvalPayload,
  saveReview,
  type ReviewQueue,
  type Decision,
  type ExceptionOptions,
} from '../app/lib/finance-review'
import { retries } from '../app/lib/request-key'
import { parseInvoiceLabels } from '../shared/finance/invoice-input'
const id = crypto.randomUUID(),
  claim_id = crypto.randomUUID(),
  job_id = crypto.randomUUID(),
  contract = crypto.randomUUID(),
  requested_at = '2026-01-03T10:00:00Z'
const row = {
  id,
  claim_id,
  job_id,
  lecturer_id: crypto.randomUUID(),
  lecturer_name: 'Ada',
  title: 'Kurs',
  scheduled_end: null,
  requested_at,
  reason: 'partial_delivery' as const,
  accepted_total: 100,
  currency: 'EUR' as const,
}
const queue: ReviewQueue = { tab: 'staff', rows: [row] }
const d: Decision = {
  action: 'approve',
  amount: '90,25',
  note: '  Geprüfte Teilleistung  ',
  contract,
  id,
  due: '2026-02-20',
}
const terms: ExceptionOptions = {
  active: null,
  maximum_amount: 100,
  contracts: [{ id: contract, version: 3, kind: 'master', effective_from: requested_at }],
  can_approve: true,
  currency: 'EUR',
}
describe('Finance review decisions', () => {
  it('validates labels in one place for existing and migrated invoice editors', () => {
    expect(parseInvoiceLabels('neu, neu,   Test')).toEqual(['neu', 'Test'])
    expect(() => parseInvoiceLabels('A\rB')).toThrow()
    expect(() => parseInvoiceLabels(Array.from({ length: 11 }, (_, i) => i).join(','))).toThrow()
  })
  it('checks current limits and the selected contract before approval', async () => {
    const rpc = vi.fn().mockResolvedValueOnce(terms).mockResolvedValueOnce(crypto.randomUUID())
    await saveReview(rpc, queue, d, retries(), terms)
    expect(rpc).toHaveBeenLastCalledWith('approve_invoice_exception', {
      p_request_id: id,
      p_contract_id: contract,
      p_amount: 90.25,
      p_due_on: d.due,
      p_note: d.note.trim(),
    })
    for (const change of [
      { contract: 'x' },
      { amount: '1,001' },
      { amount: '100.01' },
      { amount: '0' },
      { due: '2026-02-29' },
      { note: 'x' },
    ])
      expect(() => approvalPayload(terms, { ...d, ...change })).toThrow()
  })
  it('blocks lost approvals, self-service escalation, stale terms, and schedule mismatches', async () => {
    const rpc = vi.fn().mockResolvedValue({ ...terms, maximum_amount: 89 })
    await expect(saveReview(rpc, { tab: 'personal', rows: [] }, d, retries(), terms)).rejects.toThrow()
    await expect(
      saveReview(rpc, { tab: 'staff', rows: [{ ...row, reason: 'schedule_mismatch' }] }, d, retries(), terms),
    ).rejects.toThrow()
    expect(rpc).not.toHaveBeenCalled()
    await expect(saveReview(rpc, queue, d, retries(), terms)).rejects.toThrow()
    await expect(
      saveReview(rpc, queue, { ...d, action: 'revoke' }, retries(), {
        ...terms,
        active: { id: crypto.randomUUID(), amount: 20, due_on: d.due, contract_version: 3 },
      }),
    ).rejects.toThrow()
    expect(rpc.mock.calls.map(([method]) => method)).toEqual([
      'invoice_exception_options',
      'invoice_exception_options',
    ])
  })
  it('blocks unresolved company invoices', async () => {
    const rpc = vi.fn(),
      item = {
        job_title: 'Kurs',
        claim_id,
        job_id,
        requested_at,
        lecturer_name: 'Ada',
        invoices: [{ number: '1', status: 'submitted' }],
      }
    const req = { ...d, id: claim_id, action: 'company' as const }
    await expect(saveReview(rpc, { tab: 'company', rows: [item] }, req, retries())).rejects.toThrow()
    expect(rpc).not.toHaveBeenCalled()
    item.invoices[0]!.status = 'cancelled'
    await saveReview(rpc, { tab: 'company', rows: [item] }, req, retries())
    expect(rpc).toHaveBeenCalledWith('resolve_company_invoice_rejection', {
      p_claim: claim_id,
      p_note: d.note.trim(),
    })
  })
  it('keeps the same request key for retries, accepts own available claims only', async () => {
    const rpc = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValue(id),
      key = retries()
    const item = { ...row, claim_status: 'confirmed' as const, review_status: null, resolution_note: null },
      req = { ...d, id: claim_id, action: 'request' as const }
    const q: ReviewQueue = { tab: 'personal', rows: [item] }
    await expect(saveReview(rpc, q, req, key)).rejects.toThrow('offline')
    await saveReview(rpc, q, req, key)
    expect(rpc.mock.calls[0]).toEqual(rpc.mock.calls[1])
    await expect(
      saveReview(rpc, { tab: 'personal', rows: [{ ...item, review_status: 'pending' }] }, req, key),
    ).rejects.toThrow()
    expect(rpc).toHaveBeenCalledTimes(2)
  })
})
