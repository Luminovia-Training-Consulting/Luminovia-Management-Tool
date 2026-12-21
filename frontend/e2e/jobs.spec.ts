import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'

const job = '7ae903a3-b653-436a-9b99-197510f09acf'
const claim = 'a22850b5-48a5-43e9-8c37-94fd2d6c760a'
const slot = '3c3cf8cb-ee75-4115-b275-6282448d1640'
const starts_at = '2035-03-01T10:00:00Z'
const ends_at = '2035-03-01T12:00:00Z'
const title = 'Methodik 2035'
const offer = {
  id: job,
  title,
  description: 'Grundlagen',
  customer_name: 'Koordination',
  status: 'published',
  open_positions: 1,
  capacity: 1,
  confirmed_count: 0,
  delivery_type: 'online',
  location: '',
  time_zone: 'Europe/Berlin',
  currency: 'EUR',
  amount: 120,
  total_amount: 120,
  rate_unit: 'fixed_total',
  job_sessions: [{ id: slot, job_id: job, starts_at, ends_at }],
  claim_deadline: null,
  requires_contract: false,
  terms: 'Vereinbarung',
  terms_version: 3,
  first_starts_at: starts_at,
  session_count: 1,
}
const allocation = {
  id: claim,
  lecturer_id: actor,
  job_id: job,
  status: 'confirmed',
  created_at: starts_at,
  terms_version: 3,
  terms: 'Akzeptierte Fassung',
  total_amount: 120,
  currency: 'EUR',
  assignment_sessions: [{ id: slot, claim_id: claim, released_at: null, starts_at, ends_at }],
}
const totals = { currency: 'EUR', invoiced: '120.00', paid: '70.00', outstanding: '50.00' }

test('lecturer reviews the offer, confirms once and opens the accepted terms, attachment and payment history', async ({
  page,
}) => {
  const claims: unknown[] = []
  const errors: string[] = []
  const earningArgs: unknown[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const request = route.request()
    const name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'session_directory':
        return reply(['lecturer'])
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'job_discovery':
        return reply({ items: [offer], has_more: false, next_cursor: null })
      case 'job_detail':
        return reply(offer)
      case 'training_block_review':
        return reply(null)
      case 'my_job_allocation':
        return reply(claims.length ? allocation : null)
      case 'job_lifecycle':
        return reply({
          class_name: 'Gruppe A',
          meeting_url: 'https://example.invalid/lesson',
          claims: [
            {
              id: claim,
              lecturer_id: actor,
              status: 'confirmed',
              events: [{ type: 'assigned', created_at: starts_at, reason: null }],
            },
          ],
        })
      case 'assignment_withdrawals':
        return reply({
          items: [],
          claims: [{ claim_id: claim, starts_at, can_withdraw: true, requires_approval: true }],
        })
      case 'claim_job':
        claims.push(request.postDataJSON())
        return reply({ status: 'confirmed', claim_id: claim })
      case 'assignment_case_rows':
        return reply(
          request.postDataJSON().p_page === undefined
            ? [{ job_id: job, jobs: { title } }]
            : [
                {
                  id: slot,
                  claim_id: claim,
                  event_type: 'emergency_day_released',
                  created_at: starts_at,
                  job_claims: { job_id: job, jobs: { title } },
                },
              ],
        )
      case 'document_index':
        return reply([
          {
            id: slot,
            job_id: job,
            owner_id: actor,
            scope: 'job_after',
            status: 'clean',
            deleted_at: null,
            current_version_id: claim,
            created_at: starts_at,
            original_name: 'Vorbereitung.pdf',
          },
        ])
      case 'commercial_access':
        return reply({ can_manage_finance: false })
      case 'invoice_history_overview':
        return reply({ totals: [totals], months: [{ ...totals, month: '2035-03' }] })
      case 'invoice_history':
        return reply({
          items: [
            {
              id: slot,
              user_id: actor,
              user_name: 'Lehrkraft',
              number: 'TEST-2035',
              currency: 'EUR',
              status: 'approved',
              total_amount: 120,
              paid_amount: 70,
              created_at: starts_at,
              issued_on: '2035-03-01',
              due_on: '2035-04-01',
            },
          ],
          next_cursor: null,
        })
      case 'invoice_payments':
        return reply([
          {
            id: claim,
            amount: 70,
            currency: 'EUR',
            paid_at: starts_at,
            reference: 'Teilzahlung',
            voided_at: null,
            void_reason: null,
          },
        ])
      case 'finance_earnings_snapshot':
        earningArgs.push(request.postDataJSON())
        return reply([
          {
            claim_id: claim,
            job_id: job,
            lecturer_id: actor,
            title,
            lecturer_name: 'Test',
            currency: 'EUR',
            total_amount: 120,
            stage: 'invoiced',
            invoice_eligible_at: null,
            invoice_review_required: false,
            invoice_review_status: null,
            invoice_review_note: null,
          },
        ])
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page)
  await page.goto('/jobs')
  await page.getByRole('button', { name: new RegExp(title) }).click()
  const confirm = page.getByRole('button', { name: 'Auftrag verbindlich annehmen' })
  await expect(confirm).toBeDisabled()
  await page.getByRole('checkbox', { name: /Ich akzeptiere/ }).click()
  expect(claims).toEqual([])
  await confirm.click()
  await page.getByRole('link', { name: 'Bestätigten Auftrag öffnen' }).click()
  expect(claims).toEqual([{ p_job_id: job, p_terms_version: 3, p_idempotency_key: expect.any(String) }])
  await expect(page.getByRole('button', { name: 'Vorbereitung.pdf herunterladen' })).toBeVisible()
  await expect(page.getByText('Auftrag zugeteilt')).toBeVisible()
  await expect(page.getByRole('link', { name: 'Besprechung öffnen' })).toHaveAttribute(
    'href',
    'https://example.invalid/lesson',
  )
  await page.getByRole('button', { name: 'Auftrag zurückgeben' }).click()
  await expect(page.getByRole('button', { name: 'Rückgabe beantragen' })).toBeDisabled()
  await page.getByRole('button', { name: 'Abbrechen' }).click()
  await page.getByText('Bedingungen · Version 3').click()
  await expect(page.getByText('Akzeptierte Fassung')).toBeVisible()
  await page.getByRole('link', { name: 'Honorar und Abrechnung' }).click()
  await expect(page.getByRole('heading', { name: 'Auftragshonorar' })).toBeVisible()
  await expect(page.getByRole('link', { name: title })).toBeVisible()
  expect(earningArgs).toEqual([{ p_all: false, p_claim_id: claim }])
  await page.getByText('Monatsübersicht').click()
  await expect(page.getByText('03.2035 · EUR')).toBeVisible()
  await page.getByRole('button', { name: 'Zahlungsverlauf' }).click()
  await expect(page.getByText(/Teilzahlung/)).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await page.goto('/orders')
  await page.getByRole('button', { name: 'Auftragsverlauf' }).click()
  await expect(page.getByText(/Tag freigegeben/)).toBeVisible()
  expect(errors).toEqual([])
})
