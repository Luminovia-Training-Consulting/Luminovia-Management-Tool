import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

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
      case 'job_waitlist':
        return reply({
          job_id: job,
          title,
          joined: false,
          available: false,
          can_join: false,
        })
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
      case 'job_substitutions':
        expect(request.postDataJSON()).toEqual({ p_job_id: null })
        return reply([])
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
      case 'job_related_navigation':
        return reply({ course_id: null })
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
  await page.locator('button[aria-expanded]').filter({ hasText: title }).click()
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

test('Manage private reference visibility, views and scheduled releases', async ({ page }) => {
  const errors: string[] = []
  let publication = 0
  page.on('pageerror', (err) => errors.push(err.message))
  const plan = {
    version: 3,
    can_schedule: true,
    state: null,
    time_zone: 'Europe/Berlin',
    audience: null,
    invitees: [],
    opens_at: null,
    selection_ends_at: null,
  }
  await page.route('**/backend/**', async (route) => {
    const request = route.request(),
      name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'session_directory':
        return reply(['admin'])
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'job_discovery':
        return reply({ items: [offer], has_more: false, next_cursor: null })
      case 'job_detail':
        return reply(offer)
      case 'job_lifecycle':
        return reply({ can_manage: true })
      case 'training_block_review':
        return reply(null)
      case 'my_job_allocation':
        return reply(null)
      case 'saved_job_views':
        return reply([])
      case 'save_job_view': {
        const args = request.postDataJSON()
        expect(args.p_expected_version).toBe(0)
        return reply({
          id: args.p_id,
          version: 1,
          filters: args.p_filters,
          name: args.p_name,
          created_at: starts_at,
          updated_at: starts_at,
        })
      }
      case 'job_briefing':
        return reply({
          reference_url: 'https://example.invalid/',
          reference_label: 'Leitfaden',
          reference_description: 'Anleitung',
          contact_name: '',
          contact_phone: '',
          contact_email: '',
          contact_description: '',
          contact_visibility: 'after_claim',
          can_manage: false,
          can_edit: false,
          version: 2,
          has_contact: true,
          contact_visible: false,
          fallback_contact: { name: 'Hidden', email: 'private@example.invalid', phone: '' },
        })
      case 'job_publication_plan':
        return reply(plan)
      case 'job_publication_action': {
        const args = request.postDataJSON()
        expect(args).toMatchObject({
          p_job_id: job,
          p_expected_version: 3,
          p_action: 'schedule',
          p_payload: { audience: 'marketplace', lecturer_ids: [] },
        })
        publication++
        return reply({ ...plan, version: 4, state: 'released', can_schedule: false })
      }
      case 'access':
        return reply({ can_admin: false, kinds: [] })
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['jobs.manage'])
  await page.goto('/jobs')
  await page.getByText('Gespeicherte Ansichten', { exact: true }).click()
  await page.getByLabel('Name der Ansicht').fill('Meine Auswahl')
  await page.getByRole('button', { name: 'Aktuelle Filter speichern' }).click()
  await expect(page.getByRole('button', { name: 'Meine Auswahl' })).toBeVisible()
  await page.getByText(title, { exact: true }).first().click()
  await page.getByText('Hinweise und Kontakt', { exact: true }).click()
  await expect(page.getByRole('link', { name: 'Leitfaden' })).toBeVisible()
  await expect(page.getByText('private@example.invalid')).toHaveCount(0)
  await page.getByText('Veröffentlichung und Einladungen', { exact: true }).click()
  await page.getByRole('button', { name: 'Veröffentlichung prüfen' }).click()
  await expect(page.getByText('Beginn · Sofort')).toBeVisible()
  expect(publication).toBe(0)
  const confirmBtn = page.getByRole('button', { name: 'Bestätigen', exact: true })
  await expect(confirmBtn).toBeVisible()
  await expect(confirmBtn).toBeEnabled()
  await confirmBtn.click()
  await expect.poll(() => publication).toBe(1)
  expect(errors).toEqual([])
})

test('Assignment requires explicit approval of a contract exception, appeals use their own review scope', async ({
  page,
}) => {
  const errors: string[] = []
  let assigned = false,
    reviewed = false
  const lecturer = crypto.randomUUID(),
    date = new Date().toISOString()
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', async (route) => {
    const request = route.request(),
      name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'session_directory':
        return reply(['admin'])
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'job_discovery':
        return reply({ items: [offer], has_more: false, next_cursor: null })
      case 'job_detail':
        return reply(offer)
      case 'job_lifecycle':
        return reply({
          can_manage: true,
          version: 4,
          can_edit: false,
          can_duplicate: false,
          confirmed_count: assigned ? 1 : 0,
          claims: [],
        })
      case 'training_block_review':
      case 'my_job_allocation':
        return reply(null)
      case 'manual_assignment_candidates':
        return reply([
          { id: lecturer, name: 'Mia', terms_version: 6, quote: null, eligibility: 'exception_available' },
        ])
      case 'manual_assign_job_with_exception':
        expect(request.postDataJSON()).toEqual({
          p_job_id: job,
          p_lecturer_id: lecturer,
          p_expected_job_version: 4,
          p_terms_version: 6,
          p_request_id: expect.any(String),
        })
        assigned = true
        return reply({ status: 'confirmed', claim_id: claim })
      case 'assignment_removal_appeals':
        return reply(
          reviewed
            ? []
            : [
                {
                  job_id: job,
                  claim_id: claim,
                  title: 'Einspruch Kurs',
                  display_name: 'Mia',
                  removal_reason: null,
                  reason: 'Fehlerhafte Stornierung',
                  created_at: date,
                  decision: null,
                  decision_reason: null,
                },
              ],
        )
      case 'review_assignment_removal_appeal':
        expect(request.postDataJSON()).toEqual({
          p_claim_id: claim,
          p_reason: 'Stornierung geklärt',
          p_approve: true,
        })
        reviewed = true
        return reply(null)
      case 'access':
        return reply({ can_admin: false, kinds: [] })
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['jobs.manage'])
  await page.goto('/jobs?job=' + job)
  const btn = (name: string) => page.getByRole('button', { name, exact: true })
  await page.getByText('Zuweisungen und Disposition', { exact: true }).click()
  await btn('Lehrkraft zuweisen').click()
  await selectUiOption(
    page,
    page.getByRole('combobox', { name: /Lehrkraft/ }),
    'Mia · Vertragsausnahme möglich',
  )
  await expect(btn('Zuweisung bestätigen')).toBeDisabled()
  await page.getByRole('checkbox', { name: /Vertragsausnahme/ }).click()
  await btn('Zuweisung bestätigen').click()
  await expect.poll(() => assigned).toBe(true)
  await page.goto('/admin/assignments?view=appeals')
  await expect(page).toHaveURL(/job-board\?view=appeals/)
  await btn('Prüfen').click()
  await page.getByLabel('Entscheidung begründen').fill('Stornierung geklärt')
  await btn('Annehmen').click()
  expect(reviewed).toBe(false)
  await btn('Annahme bestätigen').click()
  await expect.poll(() => reviewed).toBe(true)
  expect(errors).toEqual([])
})

test('Direct board links bypass global pages, scope withdrawals to the exact job and verify the decision', async ({
  page,
}) => {
  const errors: string[] = []
  let read = 0,
    reviewed = false
  const lecturer = crypto.randomUUID()
  const item = {
    id: slot,
    claim_id: claim,
    job_id: job,
    job_title: title,
    lecturer_id: lecturer,
    lecturer_name: 'Mia',
    reason: 'Fortbildung',
    status: 'pending',
    can_review: true,
    created_at: starts_at,
  }
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', async (route) => {
    const request = route.request(),
      name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (name) {
      case 'session_directory':
        return reply(['admin'])
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'job_detail':
        expect(request.postDataJSON()).toEqual({ p_job_id: job })
        return reply(offer)
      case 'assignment_withdrawals':
        read++
        expect(request.postDataJSON()).toEqual({ p_job_id: job })
        return reply({ items: reviewed ? [] : [item], can_review: true })
      case 'review_assignment_withdrawal':
        expect(request.postDataJSON()).toEqual({
          p_withdrawal_id: slot,
          p_approve: false,
          p_reason: 'Vertretung fehlt',
          p_request_id: expect.any(String),
        })
        reviewed = true
        return reply({ id: slot, status: 'rejected' })
      case 'access':
        return reply({ can_admin: false, kinds: [] })
    }
    errors.push('Unexpected request ' + name)
    return reply(null)
  })
  await signIn(page, ['jobs.manage'])
  await page.goto('/admin/assignments?job=' + job + '&withdrawal=' + slot)
  await expect(page).toHaveURL(/job-board\?job=/)
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByText('Fortbildung')).toBeVisible()
  await selectUiOption(page, dialog.getByRole('combobox'), 'Ablehnen')
  await dialog.getByRole('textbox').fill('Vertretung fehlt')
  await dialog.getByRole('button', { name: 'Entscheidung bestätigen' }).click()
  await expect(page.getByText('Rückgabe abgelehnt.')).toBeVisible()
  expect(read).toBeGreaterThanOrEqual(3)
  expect(errors).toEqual([])
})
