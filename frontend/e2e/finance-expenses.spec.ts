import { test, expect } from '@playwright/test'
import { signIn, actor } from './isolated-login'
import { selectUiOption } from './helpers/select'

test('Own expense with verified receipt and partial approval of a different lecturer’s claim', async ({
  page,
}) => {
  const uuid = () => crypto.randomUUID(),
    id = uuid(),
    claim = uuid(),
    receipt = uuid(),
    spent = new Date().getFullYear() + '-01-01',
    other = uuid()
  const errors: string[] = [],
    actions: string[] = []
  const row = {
    id,
    claim_id: claim,
    lecturer_id: actor,
    lecturer_name: 'Test',
    customer_id: null,
    customer_name: null,
    course_id: null,
    session_id: null,
    session_starts_at: null,
    state: 'submitted',
    revision: 1,
    category: 'travel',
    spent_on: spent,
    description: 'Reise',
    currency: 'EUR',
    requested_amount: '88.45',
    approved_amount: null,
    receipt_version_id: receipt,
    receipt_name: 'Beleg.pdf',
    review_note: '',
    invoice_id: null,
    invoice_number: null,
    invoice_state: null,
    paid_on: null,
    payment_reference: null,
    title: 'Anreise',
  }
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', (route) => {
    const req = route.request(),
      url = new URL(req.url()),
      name = url.pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'session_directory':
        return reply(['admin', 'lecturer'])
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'commercial_access':
        return reply({ can_manage_finance: true, can_submit_invoice: true })
      case 'finance_earnings_snapshot':
        return reply([])
      case 'invoice_history':
        return reply({ items: [], next_cursor: null })
      case 'invoice_history_overview':
        return reply({ totals: [], months: [] })
      case 'lecturer_expense_report':
        return reply({
          items: req.postDataJSON().p_staff
            ? [row, { ...row, lecturer_id: other, id: other }]
            : actions.length
              ? [row]
              : [],
          totals: [],
        })
      case 'lecturer_expense_options':
        return reply([{ claim_id: claim, title: 'Anreise', sessions: [] }])
      case 'files':
        expect(url.searchParams.get('mode')).toBe('expense-receipt')
        return reply({
          document: {
            id: uuid(),
            owner_id: actor,
            current_version_id: receipt,
            status: 'clean',
            kind: 'expense_receipt',
            scope: 'personal',
          },
        })
      case 'lecturer_expense_invoices':
        expect(req.postDataJSON()).toEqual({ p_expense_id: other })
        return reply([])
      case 'lecturer_expense_action': {
        const { p_action, p_payload, p_expected_revision, p_expense_id } = req.postDataJSON()
        actions.push(p_action)
        if (p_action === 'submit') {
          expect(p_payload).toEqual({
            claim_id: claim,
            session_id: null,
            category: 'travel',
            spent_on: spent,
            currency: 'EUR',
            amount: '88.45',
            description: 'Reise',
            receipt_version_id: receipt,
          })
          expect(p_expected_revision).toBe(0)
          return reply({ id, revision: 1, state: 'submitted' })
        }
        expect(p_expense_id).toBe(other)
        expect(p_expected_revision).toBe(1)
        expect(p_payload).toEqual({ amount: '77', invoice_id: null, note: 'Teilbetrag' })
        return reply({ id: other, revision: 2, state: 'approved' })
      }
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['finance.manage'])
  const btn = (name: string) => page.getByRole('button', { name, exact: true })
  await page.goto('/finance?mode=personal')
  await page.getByRole('tab', { name: 'Auslagen', exact: true }).click()
  await btn('Auslage einreichen').click()
  const dialog = page.getByRole('dialog')
  await selectUiOption(page, dialog.getByRole('combobox', { name: /Auftrag/ }), 'Anreise')
  await dialog.getByLabel('Belegdatum').fill(spent)
  await dialog.getByLabel('Betrag').fill('88,45')
  await dialog.getByLabel('Beschreibung').fill('Reise')
  await dialog
    .getByLabel('Beleg hochladen')
    .setInputFiles({ name: 'Beleg.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.4 test') })
  await btn('Einreichen').click()
  expect(actions).toEqual([])
  await btn('Einreichen bestätigen').click()
  await expect(page.getByText('Auslage gespeichert.')).toBeVisible()
  await page.goto('/admin/finance')
  await page.getByRole('tab', { name: 'Auslagen', exact: true }).click()
  await expect(btn('Auslage bearbeiten')).toHaveCount(1)
  await btn('Auslage bearbeiten').click()
  await dialog.getByLabel(/Freigabebetrag/).fill('77')
  await expect(btn('Freigeben')).toBeDisabled()
  await dialog.getByLabel(/Begründung/).fill('Teilbetrag')
  await btn('Freigeben').click()
  await btn('Freigeben bestätigen').click()
  await expect(page.getByText('Auslage gespeichert.')).toBeVisible()
  expect(actions).toEqual(['submit', 'approve'])
  expect(errors).toEqual([])
})
