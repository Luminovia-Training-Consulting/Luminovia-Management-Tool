import { test, expect } from '@playwright/test'
import { signIn } from './isolated-login'
import {
  access,
  analytics,
  companyAccess,
  forecast,
  seriesOptions,
  seriesEarning,
  invoice,
  version,
} from '../tests/fixtures/finance'
import { invoiceMetadataTemplate } from '../shared/finance/invoice-metadata'
test('staff series approvals, scoped forecast and local metadata fill', async ({ page }) => {
  const errors: string[] = [],
    approvals: unknown[] = [],
    forecasts: unknown[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const request = route.request()
    const name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'session_directory':
        return reply(['admin'])
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'commercial_access':
        return reply({ can_manage_finance: true, can_submit_invoice: false })
      case 'invoice_history':
        return reply({ items: [], next_cursor: null })
      case 'invoice_history_overview':
        return reply({ totals: [], months: [] })
      case 'finance_earnings_snapshot':
        return reply([seriesEarning])
      case 'invoice_series_corrections':
        return reply({ entries: [], options: null })
      case 'invoice_series_options':
        return reply(seriesOptions)
      case 'approve_invoice_series_entry':
        approvals.push(request.postDataJSON())
        return reply(version)
      case 'analytics_access':
        return reply(companyAccess)
      case 'commission_access':
        return reply({ can_manage_gross: true })
      case 'commission_report_snapshot':
        return reply([])
      case 'analytics_report':
        return reply({ ...analytics, can_model_pipeline: true })
      case 'finance_forecast': {
        const args = request.postDataJSON()
        forecasts.push(args)
        return reply({
          ...forecast,
          from: args.p_from,
          until: args.p_until,
          pipeline_probability: args.p_pipeline_probability,
        })
      }
      case 'accounting_access':
        return reply(access)
      case 'accounting_invoices':
      case 'accounting_customer_claims_page':
        return reply({ items: [], has_more: false })
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['finance.manage', 'finance.gross.read', 'jobs.manage'])
  await page.goto('/admin/finance?series=' + invoice)
  await page.getByRole('button', { name: 'Teilrechnung freigeben' }).click()
  await page.getByPlaceholder('0,00').fill('125,00')
  await page.getByLabel('Fälligkeit').fill('2026-03-20')
  await page.getByLabel(/Begründung/).fill('Vertrag geprüft')
  await page.getByRole('button', { name: 'Angaben geprüft' }).click()
  expect(approvals).toEqual([])
  await page.getByRole('button', { name: 'Freigabe erteilen' }).click()
  await expect(page.getByText('Änderung der Abrechnung bestätigt.')).toBeVisible()
  expect(approvals).toEqual([
    {
      p_claim_id: invoice,
      p_kind: 'interim',
      p_contract_id: version,
      p_amount: 125,
      p_due_on: '2026-03-20',
      p_note: 'Vertrag geprüft',
      p_client_id: expect.any(String),
    },
  ])
  await page.goto('/admin/finance/analytics')
  await page.getByLabel('Wahrscheinlichkeit (%)').fill('50')
  await page.getByRole('button', { name: 'Prognose laden' }).click()
  await expect(page.getByText(/Bestätigte Honorare 100/)).toBeVisible()
  expect(forecasts).toEqual([
    expect.objectContaining({ p_pipeline_probability: 0, p_projection: 'browser_confirmed' }),
    expect.objectContaining({ p_pipeline_probability: 0.5 }),
  ])
  await page.goto('/admin/finance/accounting')
  await page.getByRole('button', { name: 'Kundenrechnung erfassen' }).click()
  await page.getByText('Rechnungsdaten aus JSON übernehmen').click()
  await page.getByLabel('Rechnungsdaten aus JSON').setInputFiles({
    name: 'metadata.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify(invoiceMetadataTemplate)),
  })
  await expect(page.getByLabel('Rechnungsnummer')).toHaveValue('EXAMPLE-001')
  await expect(page.getByRole('button', { name: 'Rechnung speichern' })).toBeDisabled()
  expect(errors).toEqual([])
})
