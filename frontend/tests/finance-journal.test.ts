import { it, expect, vi } from 'vitest'
import { access } from './fixtures/finance'
import { money } from '../app/lib/finance'
import { readJournal, journalDownload } from '../app/lib/finance-journal'
import { assignmentPeriod, assignmentFile, earningsFile, reconciliation } from '../app/lib/finance-assignment'
const from = '2026-03-01',
  to = '2026-03-31',
  period = { p_from: from, p_to: to }
const item = {
  kind: 'expense_reimbursement',
  id: crypto.randomUUID(),
  reverses_id: null,
  subject_id: crypto.randomUUID(),
  effective_on: from,
  recorded_at: '2026-03-02T00:00:00Z',
  currency: 'EUR',
  amount: '25.10',
  reference: '=Secret',
}
const total = {
  kind: item.kind,
  currency: item.currency,
  recorded: item.amount,
  net: item.amount,
  reversed: '0.00',
}
const snapshot = {
  schema_version: 'luminovia.settlement-journal/1',
  from,
  to,
  generated_at: item.recorded_at,
  scopes: ['lecturer'],
  items: [item],
  totals: [total],
}
it('authorizes and validates a settlement journal including exact expense totals', async () => {
  const rpc = vi.fn().mockResolvedValueOnce(access).mockResolvedValueOnce(snapshot)
  const parsed = await readJournal(rpc, period)
  expect(rpc).toHaveBeenLastCalledWith('accounting_settlement_with_expenses', period)
  const file = journalDownload(
    parsed,
    { kind: 'expense_reimbursement', posting: 'recorded', currency: 'EUR' },
    'csv',
  )
  expect(await file.blob.text()).toContain("'=Secret")
  expect(money('-0.25', 'EUR')).toContain('-0,25')
})
it('rejects mismatched periods, excessive scopes and invalid totals', async () => {
  for (const [rights, report] of [
    [access, { ...snapshot, to: '2026-04-01' }],
    [{ ...access, can_export_all_lecturers: false }, snapshot],
    [access, { ...snapshot, totals: [{ ...total, net: '25.00' }] }],
  ]) {
    await expect(
      readJournal(vi.fn().mockResolvedValueOnce(rights).mockResolvedValueOnce(report), period),
    ).rejects.toThrow()
  }
})
it('preserves original earnings decimals and requests only personal earnings', async () => {
  const rpc = vi
    .fn()
    .mockResolvedValue([
      {
        lecturer_name: 'Ada',
        title: '=SUM(A1)',
        customer_name: 'Test',
        total_amount: '123456789012345.78',
        stage: 'review',
        starts_at: null,
        currency: 'EUR',
      },
    ])
  const file = await earningsFile(rpc, false)
  expect(rpc).toHaveBeenCalledWith('finance_earnings_export', { p_all: false })
  const csv = await file!.blob.text()
  expect(csv).toContain("'=SUM(A1)")
  expect(csv).toContain('123456789012345.78')
})
it('bounds the time range and checks linked reconciliation identities', async () => {
  const input = { p_from: from, p_through: to }
  expect(assignmentPeriod.safeParse({ ...input, p_through: '2026-06-02' }).success).toBe(false)
  const rpc = vi
    .fn()
    .mockResolvedValue({
      schema_version: 1,
      from,
      through: '2026-04-10',
      time_zone: 'UTC',
      generated_at: item.recorded_at,
      assignments: [],
    })
  await expect(assignmentFile(rpc, input, 'json')).rejects.toThrow('denied')
  await expect(reconciliation(rpc, 'invalid')).rejects.toThrow()
  expect(rpc).toHaveBeenCalledTimes(1)
})

it("loads the requested assignment reconciliation and rejects a different claim", async () => {
  const claim = crypto.randomUUID();
  const row = {
    claim_id: claim,
    currency: "EUR",
    claim_status: "accepted",
    agreed_lecturer: "1200.00",
    adjustment_lecturer: "0.00",
    agreed_customer: "1800.00",
    contract_margin: "600.00",
    approved_timesheet_minutes: 120,
    recorded_teaching_minutes: null,
    delivered_minutes: 120,
    lecturer_invoices: [],
    lecturer_invoiced: null,
    lecturer_paid: null,
    lecturer_outstanding: null,
    cancellation_compensation: null,
    customer_invoice_number: null,
    customer_invoice_grouped: null,
    customer_invoiced: null,
    customer_net_invoiced: null,
    customer_received: null,
    customer_retained: null,
    customer_outstanding: null,
    expenses: [],
  };
  const rpc = vi.fn().mockResolvedValue(row);
  await expect(reconciliation(rpc, claim)).resolves.toMatchObject({
    claim_id: claim,
    agreed_lecturer: "1200.00",
  });
  expect(rpc).toHaveBeenCalledWith("assignment_finance_reconciliation", {
    p_claim_id: claim,
  });
  await expect(reconciliation(rpc, crypto.randomUUID())).rejects.toThrow();
});
