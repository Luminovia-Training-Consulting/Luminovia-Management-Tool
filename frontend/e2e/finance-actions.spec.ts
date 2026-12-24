import { test, expect } from '@playwright/test'
import { signIn, actor } from './isolated-login'
import { selectUiOption } from './helpers/select'

const job = '7ae903a3-b653-436a-9b99-197510f09acf'
const claim = 'a22850b5-48a5-43e9-8c37-94fd2d6c760a'
const version = '3c3cf8cb-ee75-4115-b275-6282448d1640'
const at = '2025-03-04T10:00:00Z'

test('versioned board changes and isolated PDF submission, approval and payment', async ({ page }) => {
  const errors: string[] = []
  const decisions: unknown[] = []
  const reversals: unknown[] = []
  const moves: unknown[] = [],
    submissions: unknown[] = [],
    reviews: unknown[] = [],
    payments: unknown[] = []
  let uploads = 0
  const invoice = {
    id: job,
    user_id: actor,
    user_name: 'Ada',
    number: 'R-42',
    currency: 'EUR',
    status: 'submitted',
    total_amount: 155,
    paid_amount: 0,
    issued_on: '2026-03-04',
    due_on: '2026-04-03',
    created_at: at,
    document_id: claim,
    document_version_id: version,
    note: '',
  }
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const request = route.request()
    const name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'session_directory':
        return reply(['admin', 'lecturer'])
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'commercial_access':
        return reply({ can_manage_finance: true, can_submit_invoice: true })
      case 'course_library': {
        const args = request.postData() ? request.postDataJSON() : null
        if (args?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        return reply([])
      }
      case 'course_card_readiness':
        return reply([])
      case 'job_board':
        return reply([
          {
            id: job,
            title: 'Methodik',
            status: moves.length ? 'published' : 'draft',
            capacity: 1,
            version: 4 + moves.length,
            can_transition: true,
            confirmed_count: 0,
          },
          {
            id: claim,
            title: 'Gebucht',
            status: 'filled',
            capacity: 1,
            confirmed_count: 1,
            can_transition: false,
            version: 1,
          },
        ])
      case 'job_board_page':
        return reply({
          items: [
            {
              id: job,
              title: 'Methodik',
              status: moves.length ? 'published' : 'draft',
              capacity: 1,
              version: 4 + moves.length,
              can_transition: true,
              confirmed_count: 0,
              created_at: at,
              course_run_id: null,
              assigned_lecturers: [],
            },
            {
              id: claim,
              title: 'Gebucht',
              status: 'filled',
              capacity: 1,
              confirmed_count: 1,
              can_transition: false,
              version: 1,
              created_at: at,
              course_run_id: null,
              assigned_lecturers: [],
            },
          ],
          has_more: false,
          next_before_at: null,
          next_before_id: null,
          lecturers: [],
        })
      case 'manage_job_offer':
        moves.push(request.postDataJSON())
        return reply(job)
      case 'finance_earnings_snapshot':
        return reply([
          {
            claim_id: claim,
            invoice_id: null,
            job_id: job,
            lecturer_id: actor,
            title: 'Kurs',
            lecturer_name: 'Test',
            currency: 'EUR',
            total_amount: 155,
            stage: 'completed',
            invoice_eligible_at: at,
            invoice_review_required: false,
            invoice_review_status: null,
            invoice_review_note: null,
          },
        ])
      case 'invoice_series_records':
        return reply([])
      case 'invoice_history':
        return reply({ items: submissions.length ? [invoice] : [], next_cursor: null })
      case 'invoice_history_overview':
        return reply({ totals: [], months: [] })
      case 'files':
        uploads++
        return reply({
          document: {
            id: claim,
            owner_id: actor,
            current_version_id: version,
            status: 'clean',
            kind: 'invoice',
            scope: 'personal',
          },
        })
      case 'submit_invoice':
        submissions.push(request.postDataJSON())
        return reply(job)
      case 'invoice_record':
        return reply([invoice])
      case 'assignment_withdrawals':
        return reply({
          can_review: true,
          items: [
            {
              id: version,
              claim_id: claim,
              job_id: job,
              lecturer_id: claim,
              job_title: 'Test',
              lecturer_name: 'Ada',
              can_review: true,
              status: 'pending',
              created_at: at,
              reason: 'Termin',
            },
          ],
        })
      case 'review_assignment_withdrawal':
        decisions.push(request.postDataJSON())
        return reply({ id: version, status: 'approved' })
      case 'review_invoice':
        reviews.push(request.postDataJSON())
        invoice.status = 'approved'
        return reply(null)
      case 'invoice_payments':
        return reply([
          {
            id: version,
            amount: 155,
            currency: 'EUR',
            paid_at: at,
            reference: 'TEST',
            voided_at: null,
            void_reason: null,
          },
        ])
      case 'void_invoice_payment':
        reversals.push(request.postDataJSON())
        invoice.paid_amount = 0
        invoice.status = 'approved'
        return reply(null)
      case 'record_invoice_payment':
        payments.push(request.postDataJSON())
        invoice.paid_amount = 155
        invoice.status = 'paid'
        return reply(version)
      case 'access':
        return reply({ can_admin: false, kinds: [] })
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['jobs.manage', 'finance.manage'])
  await page.goto('/job-board')
  await expect(page.getByLabel('Status für Gebucht')).toHaveCount(0)
  await selectUiOption(page, page.getByLabel('Status für Methodik'), 'Veröffentlicht')
  await expect(page.getByRole('heading', { name: 'Statusänderung prüfen' })).toBeVisible()
  expect(moves).toEqual([])
  await page.getByRole('button', { name: 'Auftrag veröffentlichen' }).click()
  await expect(page.getByLabel('Status für Methodik')).toContainText('Veröffentlicht')
  expect(moves).toEqual([
    {
      p_job_id: job,
      p_expected_version: 4,
      p_payload: {},
      p_request_id: expect.any(String),
      p_action: 'published',
    },
  ])
  await page.getByRole('button', { name: 'Rückgaben prüfen' }).click()
  await page.getByRole('button', { name: 'Antrag prüfen' }).click()
  await selectUiOption(
    page,
    page.getByRole('combobox', { name: 'Entscheidung' }),
    'Genehmigen und Termine freigeben',
  )
  await page.getByLabel(/Begründung/).fill('Genehmigt')
  await page.getByRole('button', { name: 'Entscheidung bestätigen' }).click()
  await expect(page.getByText('Rückgabe genehmigt.')).toBeVisible()
  expect(decisions).toEqual([
    { p_withdrawal_id: version, p_approve: true, p_reason: 'Genehmigt', p_request_id: expect.any(String) },
  ])
  await page.goto('/finance')
  await page.getByRole('button', { name: 'Rechnung einreichen', exact: true }).click()
  await page.getByRole('checkbox', { name: /Kurs/ }).click()
  await page.getByLabel('Rechnungsnummer').fill('R-42')
  await page.getByLabel('Rechnungsdatum').fill('2026-03-04')
  const send = page.getByRole('button', { name: 'Rechnung verbindlich einreichen' })
  await expect(send).toBeDisabled()
  await page
    .getByLabel('Rechnungs-PDF auswählen')
    .setInputFiles({ name: 'rechnung.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.6') })
  expect(uploads).toBe(0)
  await page.getByRole('button', { name: 'PDF hochladen' }).click()
  await expect(send).toBeEnabled()
  expect(uploads).toBe(1)
  expect(submissions).toEqual([])
  await send.click()
  await expect(page.getByText('Rechnung R-42 eingereicht.')).toBeVisible()
  expect(submissions).toEqual([
    {
      p_number: 'R-42',
      p_claim_ids: [claim],
      p_document_version_id: version,
      p_issued_on: '2026-03-04',
      p_due_on: '2026-04-03',
      p_client_id: expect.any(String),
    },
  ])
  await page.getByRole('main').getByRole('button', { name: 'Verwaltung', exact: true }).click()
  await page.getByRole('button', { name: 'Rechnung prüfen' }).click()
  await selectUiOption(page, page.getByRole('combobox', { name: 'Entscheidung' }), 'Freigeben')
  await page.getByLabel('Prüfnotiz').fill('Beleg geprüft')
  expect(reviews).toEqual([])
  await page.getByRole('button', { name: 'Rechnung freigeben' }).click()
  await expect(page.getByText('Entscheidung für Rechnung R-42 gespeichert.')).toBeVisible()
  expect(reviews).toEqual([{ p_invoice_id: job, p_status: 'approved', p_note: 'Beleg geprüft' }])
  await page.getByRole('button', { name: 'Rechnung prüfen' }).click()
  await page.getByLabel('Referenz').fill('TEST')
  await page.getByRole('button', { name: 'Zahlung buchen' }).click()
  await expect(page.getByText('Zahlung für Rechnung R-42 erfasst.')).toBeVisible()
  expect(payments).toEqual([
    {
      p_invoice_id: job,
      p_client_id: expect.any(String),
      p_reference: 'TEST',
      p_amount: 155,
      p_paid_at: expect.any(String),
    },
  ])
  await page.getByRole('button', { name: 'Zahlungsverlauf' }).click()
  await page.getByRole('button', { name: 'Zahlung stornieren' }).click()
  const reverse = page.getByRole('button', { name: 'Stornierung bestätigen' })
  await expect(reverse).toBeDisabled()
  await page.getByLabel('Stornogrund').fill('TEST')
  expect(reversals).toEqual([])
  await reverse.click()
  await expect(page.getByText('Zahlung storniert.')).toBeVisible()
  expect(reversals).toEqual([{ p_payment_id: version, p_reason: 'TEST' }])
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  expect(errors).toEqual([])
})
