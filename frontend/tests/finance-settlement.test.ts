import { it, expect, vi } from 'vitest'
import {
  ledger,
  company,
  version,
  invoice,
  access,
  customerBalances,
  staffBalances,
  staffPage,
  staffReport,
  assignment,
} from './fixtures/finance'
import { accountingPageSchema, customerSettlementSchema } from '../app/lib/finance-ledger-schema'
import {
  journalCommand,
  settlement,
  registerCommand,
  writeCustomer,
  active,
} from '../app/lib/finance-settlement'
import { lecturerDetails } from '../app/lib/finance-lecturer'
const row = accountingPageSchema.parse({ items: [ledger], has_more: false }).items[0]!
const staff = customerSettlementSchema.parse(staffBalances)
const period = { from: '2025-01-01', through: '2025-12-31' }
const input = {
  action: 'payment' as const,
  at: '2025-01-02T10:30',
  reference: 'ABC',
  amount: '42,55',
  target: '',
}

it('reads only the customer projection and refuses staff journals or mismatched balances', async () => {
  const request = vi.fn().mockResolvedValue(customerBalances)
  const customer = await settlement(request, row, true)
  expect(request).toHaveBeenCalledWith('accounting_company_settlement', { p_invoice_id: invoice })
  expect(journalCommand(row, customer, [], input)).toBeNull()
  for (const invalid of [
    staffBalances,
    { ...customerBalances, invoice_id: company },
    { ...customerBalances, currency: 'CHF' },
    { ...customerBalances, outstanding_total: '1.00' },
    { ...customerBalances, payments: [] },
  ]) {
    request.mockResolvedValueOnce(invalid)
    await expect(settlement(request, row, true)).rejects.toThrow()
  }
})
it('prevents overpayment and requires fresh permission for customer payments', async () => {
  expect(journalCommand(row, staff, [], { ...input, amount: '50.01' })).toBeNull()
  expect(journalCommand(row, staff, [], { ...input, at: '2999-12-31T23:59' })).toBeNull()
  expect(journalCommand(row, staff, [], { ...input, action: 'refund' })).toBeNull()
  const command = journalCommand(row, staff, [], input)!
  const request = vi
    .fn()
    .mockResolvedValueOnce({ ...access, can_manage_customer_invoices: false })
    .mockResolvedValueOnce(access)
    .mockResolvedValueOnce({ id: company })
  await expect(writeCustomer(request, command, version)).rejects.toThrow('not_manager')
  expect(request).toHaveBeenCalledTimes(1)
  await writeCustomer(request, command, version)
  expect(request).toHaveBeenLastCalledWith('record_customer_invoice_payment', {
    p_invoice_id: invoice,
    p_reference: 'ABC',
    p_amount: '42.55',
    p_paid_at: '2025-01-02T10:30:00.000Z',
    p_request_id: version,
  })
})
it('allows only unvoided targets and limits refunds to the net credit balance', () => {
  expect(
    active([
      { id: company, reverses_id: null },
      { id: invoice, reverses_id: company },
      { id: version, reverses_id: null },
    ]),
  ).toEqual([{ id: version, reverses_id: null }])
  const refundable = customerSettlementSchema.parse({
    ...staffBalances,
    received_total: '50.00',
    retained_total: '50.00',
    credit_total: '10.00',
    net_total: '40.00',
    outstanding_total: '0.00',
    refund_due_total: '10.00',
    status: 'refund_due',
  })
  expect(journalCommand(row, refundable, [], { ...input, action: 'refund', amount: '10.01' })).toBeNull()
  expect(journalCommand(row, refundable, [], { ...input, action: 'refund', amount: '10.00' })).toEqual({
    name: 'record_customer_invoice_refund',
    payload: {
      p_invoice_id: invoice,
      p_amount: '10.00',
      p_reference: 'ABC',
      p_refunded_at: '2025-01-02T10:30:00.000Z',
    },
  })
})
it('never mixes currencies or companies and requires discrepancy reasons and a PDF version', () => {
  const fields = { number: 'B1', issued: '2026-03-01', due: '2026-03-15', amount: '5,00', reason: '' }
  const claim = {
    claim_id: company,
    job_id: invoice,
    title: 'A',
    currency: 'EUR' as const,
    organisation_id: version,
    organisation_name: 'A',
    accepted_charge: '5.00',
  }
  expect(registerCommand(fields, '', [claim])).toBeNull()
  expect(registerCommand({ ...fields, amount: '6.00' }, version, [claim])).toBeNull()
  expect(
    registerCommand({ ...fields, reason: 'checked' }, version, [
      claim,
      { ...claim, claim_id: version, currency: 'USD' },
    ]),
  ).toBeNull()
  expect(
    registerCommand({ ...fields, reason: 'checked' }, version, [
      claim,
      { ...claim, claim_id: version, organisation_id: company },
    ]),
  ).toBeNull()
  expect(registerCommand(fields, version, [claim])).toMatchObject({
    name: 'register_customer_invoice',
    payload: { p_payload: { total_amount: '5.00', claim_ids: [company], document_version_id: version } },
  })
  expect(registerCommand({ ...fields, reason: 'checked' }, version, [], row)).toMatchObject({
    name: 'register_customer_credit_note',
    payload: { p_invoice_id: invoice, p_payload: { amount: '5.00', issued_and_reviewed: true } },
  })
})
it('preserves inclusive lecturer bounds and redacts gross after permissions change during export', async () => {
  const cursor = { at: assignment.starts_at, claim_id: assignment.claim_id }
  const request = vi
    .fn()
    .mockResolvedValueOnce({
      ...staffPage,
      next_cursor: cursor,
      summary: { ...staffPage.summary, assignments: 2 },
    })
    .mockResolvedValueOnce({ ...staffPage, items: [{ ...assignment, claim_id: company }], summary: null })
    .mockResolvedValueOnce({ ...staffReport, can_gross: false })
  const { report, assignments } = await lecturerDetails(request, version, period, true, true)
  expect(request).toHaveBeenNthCalledWith(2, 'staff_lecturer_finance_assignments', {
    p_from: period.from,
    p_until: period.through,
    p_lecturer_id: version,
    p_after_at: cursor.at,
    p_after_claim_id: invoice,
  })
  expect(request).toHaveBeenLastCalledWith('staff_lecturer_finance_report', {
    p_from: period.from,
    p_until: period.through,
    p_lecturer_id: version,
  })
  expect(report.totals.currencies[0]?.gross).toBeNull()
  expect(assignments.items.map((item) => item.platform)).toEqual([null, null])
  expect(assignments.summary?.currencies[0]?.gross).toBeNull()
})
it('rejects repeated lecturer records, incorrect cursors and mismatched account details', async () => {
  const cursor = { at: assignment.starts_at, claim_id: assignment.claim_id }
  const first = { ...staffPage, next_cursor: cursor, summary: { ...staffPage.summary, assignments: 2 } }
  await expect(
    lecturerDetails(
      vi
        .fn()
        .mockResolvedValueOnce(first)
        .mockResolvedValueOnce({ ...staffPage, summary: null }),
      version,
      period,
      true,
      true,
    ),
  ).rejects.toThrow('duplicate_assignment')
  await expect(
    lecturerDetails(
      vi.fn().mockResolvedValueOnce({ ...first, next_cursor: { ...cursor, claim_id: version } }),
      version,
      period,
      true,
      true,
    ),
  ).rejects.toThrow('invalid_assignment_page')
  await expect(
    lecturerDetails(
      vi.fn().mockResolvedValueOnce(staffPage).mockResolvedValueOnce(staffReport),
      company,
      period,
      false,
    ),
  ).rejects.toThrow('wrong_lecturer')
})

it('opens an exact managed invoice directly without scanning the register', async () => {
  const { linkedSettlement } = await import('../app/lib/finance-settlement')
  const request = vi.fn().mockResolvedValue({ ...staffBalances, invoice_number: 'Direct 42' })
  expect((await linkedSettlement(request, invoice)).invoice.number).toBe('Direct 42')
  expect(request).toHaveBeenCalledWith('accounting_customer_settlement', { p_invoice_id: invoice })
  expect(request).toHaveBeenCalledTimes(1)
  await expect(linkedSettlement(request, company)).rejects.toThrow('invalid_linked_invoice')
  request.mockResolvedValueOnce(customerBalances)
  await expect(linkedSettlement(request, invoice)).rejects.toThrow('invalid_linked_invoice')
})
