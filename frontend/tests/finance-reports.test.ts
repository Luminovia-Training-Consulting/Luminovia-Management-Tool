import { it, expect, vi } from 'vitest'
import { financeRoute } from '../app/lib/finance-routes'
import { ledgerPage, ledgerSources, ledgerExport, reviewIntake } from '../app/lib/finance-ledger'
import { reportUntil, reportOrganisations, fetchReport } from '../app/lib/finance-reports'
import { accountingCsv } from '../app/lib/finance-csv'
import {
  access,
  company,
  invoice,
  version,
  ledger,
  snapshot,
  intake,
  learning,
  reportAccess,
} from './fixtures/finance'

it('respects explicit company and admin paths while dispatching legacy report links', () => {
  expect(financeRoute('/client/finance', ['admin'], ['finance.manage'])).toBeNull()
  expect(financeRoute('/admin/finance/accounting', ['client'], ['finance.manage'])).toBeNull()
  expect(financeRoute('/finance/analytics', ['client'], [])).toMatchObject({
    redirect: '/client/finance/analytics',
  })
  expect(financeRoute('/admin/finance/analytics/learning', ['management'], ['courses.manage'])).toMatchObject(
    { section: 'learning' },
  )
  expect(
    financeRoute('/admin/finance/incoming', ['management'], ['jobs.manage', 'organisations.manage']),
  ).toMatchObject({ section: 'incoming' })
  expect(financeRoute('/admin/finance/incoming', ['admin'], ['finance.manage'])).toBeNull()
  expect(financeRoute('/finance/exports', ['senior_lecturer'], [])).toMatchObject({ scope: 'personal' })
})
it('enforces access and source regardless of mixed staff rights', async () => {
  expect(ledgerSources('company', access)).toEqual(['company'])
  expect(ledgerSources('company', { ...access, can_export_customer: false })).toEqual([])
  expect(ledgerSources('staff', access)).toEqual(['customer', 'lecturer_all'])
  expect(ledgerSources('personal', access)).toEqual(['own'])
  const request = vi.fn().mockResolvedValue({ items: [ledger], has_more: false })
  await ledgerPage(request, 'company', '  Nord  ')
  expect(request).toHaveBeenCalledWith('accounting_invoice_search', {
    p_source: 'company',
    p_search: 'Nord',
    p_before_id: null,
    p_before_at: null,
    p_limit: 40,
  })
  await expect(ledgerPage(request, 'company', '', ledger)).rejects.toThrow()
  await expect(ledgerPage(request, 'own', '')).rejects.toThrow()
  for (const change of [
    { paid_total: '1.00' },
    { accepted_charge_total: '50.00' },
    { difference_reason: 'private' },
  ]) {
    request.mockResolvedValueOnce({ items: [{ ...ledger, ...change }], has_more: false })
    await expect(ledgerPage(request, 'company', '')).rejects.toThrow()
  }
})
it('matches immutable company snapshots against selected IDs and neutralizes CSV formulas', async () => {
  const request = vi.fn().mockResolvedValue(snapshot)
  await expect(ledgerExport(request, 'company', [invoice, invoice], version)).rejects.toThrow()
  expect(request).not.toHaveBeenCalled()
  await expect(ledgerExport(request, 'company', [company], version)).rejects.toThrow()
  request.mockResolvedValueOnce({ ...snapshot, invoices: [{ ...ledger, number: ' =1+1' }] })
  const result = await ledgerExport(request, 'company', [invoice], version)
  expect(request).toHaveBeenLastCalledWith('create_accounting_export', {
    p_source: 'company',
    p_invoice_ids: [invoice],
    p_request_id: version,
  })
  expect(accountingCsv(result)).toContain('"\' =1+1"')
  expect(accountingCsv(result)).toContain('"50.00"')
})
it('requires a checked PDF and a discrepancy reason before sending an intake decision', async () => {
  const request = vi.fn().mockResolvedValue({ ...intake, status: 'approved' })
  await expect(reviewIntake(request, intake, 'approve', 'checked', false, version)).rejects.toThrow()
  await expect(reviewIntake(request, intake, 'approve', '', true, version)).rejects.toThrow()
  await expect(reviewIntake(request, intake, 'reject', '  ', false, version)).rejects.toThrow()
  expect(request).not.toHaveBeenCalled()
  await reviewIntake(request, intake, 'approve', ' checked ', true, version)
  expect(request).toHaveBeenCalledWith('review_company_invoice_intake', {
    p_intake_id: invoice,
    p_expected_version: 7,
    p_action: 'approve',
    p_request_id: version,
    p_reason: 'checked',
  })
  await expect(reviewIntake(request, intake, 'reject', 'mismatch', false, version)).rejects.toThrow()
})
it('uses inclusive calendar days and exclusive API bounds independent of DST', () => {
  expect(reportUntil('2024-02-29', '2024-03-31')).toBe('2024-04-01')
  expect(reportUntil('2024-02-29', '2024-02-28')).toBeNull()
  expect(reportUntil('2025-02-29', '2025-03-01')).toBeNull()
  expect(reportUntil('2024-01-01', '2026-01-01')).toBeNull()
})
it('never selects a staff-only organisation or an assessment for a company', async () => {
  expect(reportOrganisations('company', true, reportAccess)).toEqual([{ id: company, name: 'Nord' }])
  expect(() => reportOrganisations('company', true, { ...reportAccess, organisations: [] })).toThrow()
  const request = vi.fn().mockResolvedValue(learning)
  const filters = {
    from: '2026-01-01',
    through: '2026-01-31',
    search: 'Ada',
    status: 'running',
    organisation: company,
  }
  await expect(
    fetchReport(request, 'company', true, [company], { ...filters, organisation: version }),
  ).rejects.toThrow()
  expect(request).not.toHaveBeenCalled()
  await fetchReport(request, 'company', true, [company], filters, 2)
  expect(request).toHaveBeenCalledWith('learning_analytics_report', {
    p_scope: 'company',
    p_organisation_id: company,
    p_from: filters.from,
    p_until: '2026-02-01',
    p_status: 'running',
    p_search: 'Ada',
    p_page: 2,
  })
  request.mockResolvedValueOnce({
    ...learning,
    assessment: { metric_version: 1, minimum_learner_count: 3, courses: [] },
  })
  await expect(fetchReport(request, 'company', true, [company], filters)).rejects.toThrow(
    'unexpected_company',
  )
})

it('discards staff margin figures returned to a company route', async () => {
  const { analytics } = await import('./fixtures/finance')
  const filters = {
    from: '2026-01-01',
    through: '2026-01-31',
    search: '',
    status: 'all',
    organisation: company,
  }
  const request = vi.fn().mockResolvedValue(analytics)
  expect((await fetchReport(request, 'company', false, [company], filters)).analytics?.months).toHaveLength(1)
  const invalid = structuredClone(analytics)
  Object.assign(invalid.months[0]!.currencies.EUR, { known_platform_margin: 10 })
  request.mockResolvedValueOnce(invalid)
  await expect(fetchReport(request, 'company', false, [company], filters)).rejects.toThrow('analytics_scope')
})

it('writes workload once per month and preserves every currency independently', async () => {
  const { analytics } = await import('./fixtures/finance')
  const { financeCsvRows } = await import('../app/lib/finance-report-export')
  const rows = financeCsvRows(analytics, {
    scope: 'company',
    organisation: company,
    period: { from: '2026-01-01', through: '2026-01-31' },
  })
  expect(rows.map((row) => row[8])).toEqual(['row_type', 'workload', 'currency', 'currency'])
  expect(rows.map((row) => row[10])).toEqual(['past_assignments', 3, null, null])
  expect(rows.map((row) => row[9])).toEqual(['currency', null, 'EUR', 'AUD'])
})

it('preserves explicit legacy analytics scopes without substituting a broader audience', () => {
  expect(
    financeRoute('/finance/analytics', ['lecturer', 'admin', 'client'], ['finance.manage'], 'company'),
  ).toMatchObject({ scope: 'company', redirect: '/client/finance/analytics' })
  expect(financeRoute('/finance/analytics', ['lecturer', 'admin'], ['finance.manage'], 'company')).toBeNull()
  expect(
    financeRoute('/client/finance/analytics', ['client', 'admin'], ['finance.manage'], 'staff'),
  ).toMatchObject({ scope: 'company' })
})

it('pins spending to one current company and never accepts a different company or repeated month', async () => {
  const { companySpending } = await import('../app/lib/finance-reports')
  const { companyAccess } = await import('./fixtures/finance')
  const row = {
    organisation_id: company,
    organisation_name: 'Nord',
    time_zone: 'Europe/Berlin',
    currency: 'EUR',
    month_start: '2026-03-01',
    gross_amount: 500,
    claim_count: 3,
  }
  const request = vi.fn().mockResolvedValueOnce(companyAccess).mockResolvedValueOnce([row])
  expect((await companySpending(request, '')).rows).toEqual([row])
  expect(request).toHaveBeenLastCalledWith('company_monthly_spending_window', {
    p_organisation_id: company,
    p_as_of: expect.any(String),
  })
  await expect(companySpending(vi.fn().mockResolvedValue(companyAccess), version)).rejects.toThrow(
    'company_scope',
  )
  for (const rows of [[row, row], [{ ...row, organisation_id: version }]]) {
    await expect(
      companySpending(vi.fn().mockResolvedValueOnce(companyAccess).mockResolvedValueOnce(rows), company),
    ).rejects.toThrow('company_scope')
  }
})
