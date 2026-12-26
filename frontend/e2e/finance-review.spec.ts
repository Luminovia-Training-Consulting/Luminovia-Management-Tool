import { test, expect } from '@playwright/test'
import { signIn } from './isolated-login'

test('Finance review deep link filters by exact request and checks the contract again before approval', async ({
  page,
}) => {
  const id = crypto.randomUUID(),
    contract = crypto.randomUUID(),
    requested_at = '2026-01-03T10:00:00Z'
  const row = {
    id,
    claim_id: crypto.randomUUID(),
    job_id: crypto.randomUUID(),
    lecturer_id: crypto.randomUUID(),
    lecturer_name: 'Ada',
    title: 'Teilkurs',
    scheduled_end: null,
    requested_at,
    reason: 'partial_delivery',
    accepted_total: 100,
    currency: 'EUR',
  }
  const errors: string[] = [],
    actions: unknown[] = []
  let checks = 0
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', (route) => {
    const req = route.request(),
      url = new URL(req.url()),
      name = url.pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'session_directory':
        return reply(['admin'])
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'commercial_access':
        return reply({ can_manage_finance: true, can_submit_invoice: false })
      case 'finance_earnings_snapshot':
        return reply([])
      case 'invoice_history':
        return reply({ items: [], next_cursor: null })
      case 'invoice_history_overview':
        return reply({ totals: [], months: [] })
      case 'invoice_review_cases':
        expect(url.searchParams.get('id')).toBe('eq.' + id)
        return reply([row])
      case 'invoice_exception_options':
        checks++
        expect(req.postDataJSON()).toEqual({ p_request_id: id })
        return reply({
          active: null,
          maximum_amount: 100,
          contracts: [{ id: contract, version: 3, kind: 'master', effective_from: requested_at }],
          can_approve: true,
          currency: 'EUR',
        })
      case 'approve_invoice_exception':
        actions.push(req.postDataJSON())
        return reply(crypto.randomUUID())
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['finance.manage'])
  await page.goto('/finance?reviewRequest=' + id)
  await page.getByRole('button', { name: 'Ausnahme prüfen' }).click()
  const dialog = page.getByRole('dialog'),
    save = dialog.getByRole('button', { name: 'Ausnahme freigeben' })
  await dialog.getByLabel(/Betrag bis/).fill('100,01')
  await dialog.getByLabel('Fällig am').fill('2026-03-01')
  await dialog.getByLabel(/Begründung/).fill('Termin geklärt')
  await expect(save).toBeDisabled()
  await dialog.getByLabel(/Betrag bis/).fill('90,25')
  await save.click()
  await expect(page.getByText('Vorgang gespeichert.')).toBeVisible()
  expect(checks).toBe(2)
  expect(actions).toEqual([
    {
      p_request_id: id,
      p_contract_id: contract,
      p_amount: 90.25,
      p_due_on: '2026-03-01',
      p_note: 'Termin geklärt',
    },
  ])
  expect(errors).toEqual([])
})
