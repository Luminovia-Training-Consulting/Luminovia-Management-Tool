import { it, expect } from 'vitest'
import { earningRequest, parseEarnings, parsePayments } from '../app/lib/finance-details'
import { linkedInvoice, type FinanceInvoice } from '../app/lib/finance'
const actor = '22ad2ff3-f8ae-49be-95e3-ae552c52be62'
const job = '7ae903a3-b653-436a-9b99-197510f09acf'
const claim = 'a22850b5-48a5-43e9-8c37-94fd2d6c760a'
const row = {
  claim_id: claim,
  job_id: job,
  lecturer_id: actor,
  title: 'Kurs',
  lecturer_name: 'Test',
  currency: 'EUR',
  total_amount: 155,
  stage: 'completed',
  invoice_eligible_at: null,
  invoice_review_required: false,
  invoice_review_status: null,
  invoice_review_note: null,
}
it('pins earnings to personal ownership and the exact requested claim', () => {
  expect(earningRequest('personal', claim)).toEqual({ p_all: false, p_claim_id: claim })
  expect(earningRequest('staff')).toEqual({ p_all: true })
  expect(() => earningRequest('staff', '')).toThrow()
  expect(parseEarnings([row], actor, 'personal', claim)).toEqual([row])
  expect(() => parseEarnings([row], job, 'personal')).toThrow()
  expect(() => parseEarnings([row], actor, 'staff', job)).toThrow()
  expect(() => parseEarnings([row, row], actor, 'staff')).toThrow()
})
it('keeps reversed payments visible and rejects cross-currency or duplicated records', () => {
  const invoice = { currency: 'EUR' } as FinanceInvoice
  const payment = {
    id: job,
    amount: 20,
    currency: 'EUR',
    paid_at: '2026-03-04T10:00:00Z',
    reference: 'ABC',
    voided_at: '2026-03-05T10:00:00Z',
    void_reason: 'Korrektur',
  }
  expect(parsePayments([payment], invoice)).toEqual([payment])
  expect(() => parsePayments([{ ...payment, currency: 'AUD' }], invoice)).toThrow()
  expect(() => parsePayments([payment, payment], invoice)).toThrow()
})

it('checks invoice ownership and the exact link even when multiple records come back', () => {
  const invoice = {
    id: job,
    user_id: actor,
    user_name: 'Ada',
    number: '1',
    currency: 'EUR',
    status: 'paid',
    total_amount: 42,
    paid_amount: 42,
    issued_on: '2026-03-04',
    due_on: '2026-03-14',
    created_at: '2026-03-04T10:00:00Z',
  }
  expect(linkedInvoice([invoice], actor, 'personal', job)).toEqual([invoice])
  expect(() => linkedInvoice([invoice], claim, 'personal', job)).toThrow()
  expect(() => linkedInvoice([invoice], actor, 'staff', claim)).toThrow()
  expect(() => linkedInvoice([invoice, invoice], actor, 'staff', job)).toThrow()
})
