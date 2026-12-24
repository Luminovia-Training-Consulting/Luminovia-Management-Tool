import { analytics, companyAccess } from '../tests/fixtures/finance'
import { test, expect } from '@playwright/test'
import { signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'
import {
  access,
  ledger,
  company,
  version,
  invoice,
  intake,
  learning,
  reportAccess,
  snapshot,
} from '../tests/fixtures/finance'

test('mixed roles keep company exports and learning separate from staff intake decisions', async ({
  page,
}) => {
  const errors: string[] = [],
    exports: unknown[] = [],
    reviews: unknown[] = [],
    reports: unknown[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const request = route.request()
    const name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'session_directory':
        return reply(['admin', 'client', 'lecturer'])
      case 'accounting_access':
        return reply(access)
      case 'accounting_invoices':
        if (request.postDataJSON().p_source !== 'company') errors.push('wrong source')
        return reply({ items: [ledger], has_more: false })
      case 'create_accounting_export':
        exports.push(request.postDataJSON())
        return reply(snapshot)
      case 'company_invoice_intakes':
        return reply({ items: [intake], next_cursor: null })
      case 'review_company_invoice_intake':
        reviews.push(request.postDataJSON())
        return reply({ ...intake, status: 'approved' })
      case 'company_monthly_spending_window':
        if (request.postDataJSON().p_organisation_id !== company) errors.push('wrong spending scope')
        return reply([
          {
            organisation_id: company,
            organisation_name: 'Nord',
            time_zone: 'Europe/Berlin',
            currency: 'EUR',
            month_start: '2026-03-01',
            gross_amount: 500,
            claim_count: 3,
          },
        ])
      case 'analytics_access':
        return reply(companyAccess)
      case 'analytics_report':
        if (
          request.postDataJSON().p_scope !== 'company' ||
          request.postDataJSON().p_organisation_id !== company
        )
          errors.push('wrong analytics scope')
        return reply(analytics)
      case 'learning_analytics_access':
        return reply(reportAccess)
      case 'learning_analytics_report':
        reports.push(request.postDataJSON())
        return reply(learning)
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['finance.manage', 'finance.gross.read'])
  await page.goto('/client/finance')
  await expect(page.getByRole('heading', { name: 'R-100', exact: true })).toBeVisible()
  await expect(page.getByText('Erfasst', { exact: true })).toBeVisible()
  await page.getByRole('link', { name: 'Exporte', exact: true }).click()
  await expect(page).toHaveURL(/\/client\/finance\/exports(?:$|\?)/)
  await page.getByRole('button', { name: 'Auswählen', exact: true }).click()
  await expect(page.getByText('2026-03 · 3 Zusagen')).toBeVisible()
  expect(exports).toEqual([])
  await page.getByRole('button', { name: 'Exportieren (1)', exact: true }).click()
  const download = page.waitForEvent('download')
  await page.getByRole('menuitem', { name: 'Als CSV exportieren' }).click()
  expect((await download).suggestedFilename()).toBe('luminovia-accounting-' + version + '.csv')
  expect(exports).toEqual([
    { p_source: 'company', p_invoice_ids: [invoice], p_request_id: expect.any(String) },
  ])
  await page.getByRole('link', { name: 'Auswertung', exact: true }).click()
  await expect(page).toHaveURL(/\/client\/finance\/analytics(?:$|\?)/)
  await expect(page.getByRole('term').filter({ hasText: 'Auftragswert bisher' })).toBeVisible()
  await page.getByRole('button', { name: /^Exportieren/ }).click()
  const reportDownload = page.waitForEvent('download')
  await page.getByRole('menuitem', { name: 'Als JSON exportieren' }).click()
  expect((await reportDownload).suggestedFilename()).toContain('luminovia-finance-analytics-company-')
  await page.getByRole('link', { name: 'Lernbericht' }).click()
  await expect(page).toHaveURL(/\/client\/finance\/analytics\/learning(?:$|\?)/)
  await expect(page.getByLabel('Lernanalyse-Kennzahlen')).toContainText(/Kurse\s*0/)
  expect(reports).toEqual([
    expect.objectContaining({ p_scope: 'company', p_organisation_id: company, p_page: 1 }),
  ])
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await page.goto('/admin/finance/incoming')
  await page.getByRole('button', { name: 'Rechnung prüfen' }).click()
  await page.getByRole('button', { name: 'PDF und Betrag geprüft' }).click()
  const approve = page.getByRole('button', { name: 'Rechnung freigeben' })
  await expect(approve).toBeDisabled()
  await page.getByLabel(/Begründung/).fill('Ergänzung geprüft')
  expect(reviews).toEqual([])
  await approve.click()
  await expect(page.getByText(/wurde im Rechnungsbuch erfasst/)).toBeVisible()
  expect(reviews).toEqual([
    {
      p_intake_id: invoice,
      p_expected_version: 7,
      p_action: 'approve',
      p_request_id: expect.any(String),
      p_reason: 'Ergänzung geprüft',
    },
  ])
  expect(errors).toEqual([])
})

import { customerBalances, staffBalances, profile, staffReport, staffPage } from '../tests/fixtures/finance'
test('customer settlements hide staff journals, staff records payments and exports lecturer assignments', async ({
  page,
}) => {
  const errors: string[] = [],
    payments: unknown[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const request = route.request()
    const name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'session_directory':
        return reply(['admin', 'client'])
      case 'accounting_access':
        return reply(access)
      case 'accounting_invoices':
        return reply({ items: [ledger], has_more: false })
      case 'accounting_customer_settlement':
        return reply(staffBalances)
      case 'accounting_company_settlement':
        return reply(customerBalances)
      case 'accounting_customer_credit_notes':
        return reply({ items: [], has_more: false })
      case 'record_customer_invoice_payment':
        payments.push(request.postDataJSON())
        return reply({ id: company })
      case 'staff_lecturer_finance_accounts':
        return reply([profile])
      case 'staff_lecturer_finance_report':
        return reply(staffReport)
      case 'staff_lecturer_finance_assignments':
        return reply(staffPage)
      case 'analytics_access':
        return reply(companyAccess)
      case 'company_monthly_spending_window':
        return reply([])
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['finance.manage', 'finance.gross.read'])
  await page.goto('/client/finance/accounting')
  await page.getByRole('button', { name: 'Abrechnung ansehen' }).click()
  await expect(page.getByText('Nach Gutschriften')).toBeVisible()
  await expect(page.getByLabel('Referenz')).toHaveCount(0)
  await page.goto('/admin/finance/accounting')
  await page.getByRole('button', { name: 'Abrechnung ansehen' }).click()
  await page.getByPlaceholder('0,00').fill('40,00')
  await page.getByLabel('Zeitpunkt (UTC)').fill('2025-01-02T10:30')
  await page.getByLabel('Referenz').fill('ABC')
  await page.getByRole('button', { name: 'Buchung geprüft' }).click()
  expect(payments).toEqual([])
  await page.getByRole('button', { name: 'Zahlung erfassen' }).click()
  await expect(page.getByText('Buchung gespeichert.')).toBeVisible()
  expect(payments).toEqual([
    {
      p_invoice_id: invoice,
      p_amount: '40.00',
      p_paid_at: '2025-01-02T10:30:00.000Z',
      p_reference: 'ABC',
      p_request_id: expect.any(String),
    },
  ])
  await page.goto('/admin/finance/accounting?customerInvoice=' + invoice)
  await expect(page.getByText('Nach Gutschriften')).toBeVisible()
  await page.getByRole('dialog').getByRole('button', { name: 'Schlie\u00dfen' }).click()
  await expect(page).toHaveURL(/\/admin\/finance\/accounting$/)
  await page.goto('/admin/finance/analytics?view=lecturer')
  await selectUiOption(page, page.getByRole('combobox', { name: 'Lehrkraft' }), profile.display_name)
  await page.getByRole('button', { name: 'Abrechnung laden' }).click()
  await expect(page.getByText(/Grundlagen/)).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await page.getByRole('button', { name: /^Exportieren/ }).click()
  const download = page.waitForEvent('download')
  await page.getByRole('menuitem', { name: 'Als CSV exportieren' }).click()
  expect((await download).suggestedFilename()).toContain('luminovia-lecturer-finance-')
  expect(errors).toEqual([])
})
