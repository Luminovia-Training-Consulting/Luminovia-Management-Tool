// @vitest-environment happy-dom
import { mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'
import FinanceReconciliation from '../app/components/organisms/FinanceReconciliation.vue'
import { assignmentFile, reconciliation } from '../app/lib/finance-assignment'
import { tableError } from '../app/lib/table-transfer'

const claimId = 'a22850b5-48a5-43e9-8c37-94fd2d6c760a'
const otherClaimId = 'b22850b5-48a5-43e9-8c37-94fd2d6c760b'
const jobId = '7ae903a3-b653-436a-9b99-197510f09acf'
const invoiceId = '045360e7-cb22-42d2-8d55-11fc4d8745f3'

const report = {
  claim_id: claimId,
  currency: 'EUR' as const,
  claim_status: 'completed',
  agreed_lecturer: '1000.00',
  adjustment_lecturer: '150.00',
  agreed_customer: '2000.00',
  contract_margin: '850.00',
  approved_timesheet_minutes: 240,
  recorded_teaching_minutes: 250,
  delivered_minutes: 240,
  lecturer_invoices: [{ id: invoiceId, number: 'L-2026-01', state: 'approved', amount: '1150.00' }],
  lecturer_invoiced: '1150.00',
  lecturer_paid: '500.00',
  lecturer_outstanding: '650.00',
  cancellation_compensation: null,
  customer_invoice_id: invoiceId,
  customer_invoice_number: 'K-2026-09',
  customer_invoice_grouped: true,
  customer_invoiced: '2000.00',
  customer_net_invoiced: '1900.00',
  customer_received: '1000.00',
  customer_retained: '1000.00',
  customer_outstanding: '900.00',
  expenses: [{ currency: 'USD' as const, approved: '120.50', paid: '20.50', outstanding: '100.00' }],
}

describe('assignment finance reconciliation & transfer errors', () => {
  it('validates linked claim_id in reconciliation and assignmentFile', async () => {
    const rpc = vi.fn().mockResolvedValueOnce(report)
    expect(await reconciliation(rpc, claimId)).toEqual(report)
    rpc.mockResolvedValueOnce({ ...report, claim_id: otherClaimId })
    await expect(reconciliation(rpc, claimId)).rejects.toThrow('denied')

    const period = { p_from: '2026-03-01', p_through: '2026-03-31' }
    const exported = {
      schema_version: 1,
      from: period.p_from,
      through: period.p_through,
      time_zone: 'UTC',
      generated_at: '2026-03-31T10:00:00Z',
      assignments: [
        {
          claim_id: claimId,
          job_id: jobId,
          title: 'Kurs A',
          lecturer_name: 'Ada',
          customer_name: 'Nord',
          finance: { ...report, claim_id: otherClaimId },
        },
      ],
    }
    rpc.mockResolvedValueOnce(exported)
    await expect(assignmentFile(rpc, period, 'json')).rejects.toThrow('denied')
    rpc.mockResolvedValueOnce({
      ...exported,
      assignments: [{ ...exported.assignments[0], finance: report }],
    })
    const file = await assignmentFile(rpc, period, 'csv')
    expect(file?.name).toBe('luminovia-assignment-settlement-2026-03-01-2026-03-31.csv')
  })

  it('renders FinanceReconciliation amounts, minutes, invoices, grouped notice, expenses, and retry', async () => {
    const view = mount(FinanceReconciliation, {
      props: { report, loading: false },
    })
    const text = view.text()
    expect(text).toContain('completed')
    expect(text).toContain('1.000,00')
    expect(text).toContain('2.000,00')
    expect(text).toContain('850,00')
    expect(text).toContain('240 min')
    expect(text).toContain('250 min')
    expect(text).toContain('L-2026-01')
    expect(text).toContain('Genehmigt')
    expect(text).toContain('K-2026-09')
    expect(text).toContain('Diese Rechnung umfasst mehrere Aufträge')
    expect(text).toContain('USD')
    expect(text).toContain('120,50')
    view.unmount()

    const failed = mount(FinanceReconciliation, {
      props: { loading: false, failure: 'unavailable' },
    })
    await failed.get('button').trigger('click')
    expect(failed.emitted('retry')).toHaveLength(1)
    failed.unmount()
  })

  it('maps HTTP statuses, timeouts, and network failures specifically in tableError', () => {
    expect(tableError({ status: 405 })).toContain('HTTP_405')
    expect(tableError({ status: 401 })).toContain('HTTP_401')
    expect(tableError({ status: 403 })).toContain('HTTP_403')
    expect(tableError({ status: 429 })).toContain('HTTP_429')
    expect(tableError({ status: 503 })).toContain('HTTP_503')
    expect(tableError({ code: '42501' })).toContain('42501')
    expect(tableError(new DOMException('timed out', 'TimeoutError'))).toContain('TIMEOUT')
    expect(tableError(new TypeError('Failed to fetch'))).toContain('NETWORK_ERROR')
  })
})
