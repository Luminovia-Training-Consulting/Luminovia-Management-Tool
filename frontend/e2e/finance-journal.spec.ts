import { test, expect } from '@playwright/test'
import { signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'
import { access } from '../tests/fixtures/finance'
test('Staff export scopes, exact expense journal and earnings downloads', async ({ page }) => {
  const errors: string[] = []
  let loads = 0
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', (route) => {
    const req = route.request(),
      name = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'session_directory':
        return reply(['admin'])
      case 'commercial_access':
        return reply({ can_manage_finance: true, can_submit_invoice: false })
      case 'accounting_access':
        return reply(access)
      case 'accounting_invoices':
        return reply({ items: [], has_more: false })
      case 'finance_earnings_export':
        expect(req.postDataJSON()).toEqual({ p_all: true })
        return reply([
          {
            title: 'Lehre',
            lecturer_name: 'Ada',
            customer_name: 'Test',
            starts_at: null,
            currency: 'EUR',
            total_amount: '126.20',
            stage: 'paid',
          },
        ])
      case 'accounting_settlement_with_expenses': {
        const { p_from: from, p_to: to } = req.postDataJSON(),
          recorded_at = from + 'T10:00:00Z',
          kind = 'expense_reimbursement'
        loads++
        return reply({
          schema_version: 'luminovia.settlement-journal/1',
          from,
          to,
          generated_at: recorded_at,
          scopes: ['lecturer'],
          items: [
            {
              kind,
              id: crypto.randomUUID(),
              reverses_id: null,
              subject_id: crypto.randomUUID(),
              effective_on: from,
              recorded_at,
              currency: 'EUR',
              amount: '27.23',
              reference: 'FAHRT-ONE',
            },
          ],
          totals: [{ kind, currency: 'EUR', recorded: '27.23', reversed: '0.00', net: '27.23' }],
        })
      }
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['finance.manage', 'finance.gross.read'])
  await page.goto('/admin/finance/exports')
  const btn = (name: string) => page.getByRole('button', { name, exact: true })
  const [earnings] = await Promise.all([page.waitForEvent('download'), btn('Honorare als CSV').click()])
  expect(earnings.suggestedFilename()).toBe('luminovia-earnings.csv')
  await btn('Abrechnungsjournal').click()
  await btn('Vorschau').click()
  await expect(page.getByText('FAHRT-ONE')).toBeVisible()
  await selectUiOption(page, page.getByRole('dialog').getByRole('combobox', { name: /Buchung/ }), 'Storniert')
  await expect(page.getByText('FAHRT-ONE')).toHaveCount(0)
  await btn('Exportieren').click()
  const [journal] = await Promise.all([
    page.waitForEvent('download'),
    page.getByRole('menuitem', { name: 'Zusammenfassung (CSV)' }).click(),
  ])
  expect(journal.suggestedFilename()).toMatch(/-reversed-totals.csv$/)
  expect(loads).toBe(2)
  expect(errors).toEqual([])
})
