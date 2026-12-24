import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'
import {
  access,
  analytics,
  companyAccess,
  intake,
  invoice,
  ledger,
  snapshot,
} from '../tests/fixtures/finance'

const claim = 'd4f1a10a-5b20-4f7c-8e33-9f21f9937111'
const runId = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const assignmentId = '8d493548-e6f0-4a8c-823a-b73e302c9d51'
const versionId = '3c3cf8cb-ee75-4115-b275-6282448d1640'
const at = '2026-06-07T10:00:00Z'

test('course workspace mounts assignments, submissions and participant upload', async ({ page }) => {
  const errors: string[] = []
  const submitted: unknown[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(['participant'])
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'calendar_course_runs':
        return reply({ items: [], next_after: null })
      case 'global_calendar_events':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: true })
      case 'my_course_workspaces':
        return reply({
          items: [
            {
              id: runId,
              title: 'Aufgabenkurs',
              starts_at: at,
              ends_at: at,
              time_zone: 'Europe/Berlin',
              lms_enabled: true,
              organisation_name: null,
              instructor_names: ['Alex Beispiel'],
              session_count: 1,
              elapsed_session_count: 0,
            },
          ],
          next_cursor: null,
        })
      case 'course_workspace':
        return reply({
          id: runId,
          title: 'Aufgabenkurs',
          time_zone: 'Europe/Berlin',
          lms_enabled: true,
          access: {
            lms_enabled: true,
            manager: false,
            staff: false,
            teacher: false,
            client: false,
            learner: true,
          },
          sessions: [{ id: actor, starts_at: at, ends_at: at, can_check_in: false }],
          resources: [],
        })
      case 'course_assignments':
        return reply({
          can_manage: false,
          assignments: [
            { id: assignmentId, title: 'Fallstudie 1', due_at: '2030-07-01T10:00:00Z', published_version: 1 },
          ],
          detail:
            req.postDataJSON().p_assignment_id === assignmentId
              ? {
                  assignment_id: assignmentId,
                  title: 'Fallstudie 1',
                  instructions: 'Lade deine Lösung als PDF hoch.',
                  due_at: '2030-07-01T10:00:00Z',
                  effective_due_at: '2030-07-01T10:00:00Z',
                  max_attempts: 2,
                  version: 1,
                  published_version: 1,
                  can_submit: true,
                  extensions: [],
                  teams: [],
                  rubric: [
                    {
                      label: 'Inhalt',
                      levels: [
                        { label: 'Offen', points: 0 },
                        { label: 'Erfüllt', points: 10 },
                      ],
                    },
                  ],
                  attempts: [],
                }
              : null,
        })
      case 'course_submissions':
        return reply({
          enabled: true,
          can_manage: false,
          can_upload: true,
          next: null,
          entries: [
            {
              version_id: versionId,
              name: 'Entwurf.pdf',
              size_bytes: 1024,
              submitted_at: at,
              participant: 'Teilnehmerin',
              can_withdraw: true,
            },
          ],
        })
      case 'files':
        return reply({
          document: {
            id: invoice,
            owner_id: actor,
            uploaded_by: actor,
            current_version_id: versionId,
            status: 'clean',
            kind: 'participant_submission',
            scope: 'personal',
          },
        })
      case 'course_assignment_action':
        submitted.push(req.postDataJSON())
        return reply({ id: assignmentId })
      default:
        return route.fallback()
    }
  })
  await signIn(page, [])
  await page.goto('/lms?run=' + runId + '&assignment=' + assignmentId)
  await expect(page.getByText('Lade deine Lösung als PDF hoch.')).toBeVisible()
  await expect(page.getByText('Entwurf.pdf')).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  expect(submitted).toEqual([])
  expect(errors).toEqual([])
})

test('finance reconciliation, exports, incoming all filter and help/assistance hub', async ({ page }) => {
  const errors: string[] = []
  const incomingFilters: unknown[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(['admin', 'lecturer'])
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'commercial_access':
        return reply({ can_manage_finance: true, can_submit_invoice: true })
      case 'accounting_access':
        return reply(access)
      case 'accounting_invoices':
        return reply({ items: [ledger], has_more: false })
      case 'create_accounting_export':
        return reply(snapshot)
      case 'analytics_access':
        return reply(companyAccess)
      case 'analytics_report':
        return reply(analytics)
      case 'finance_earnings_snapshot':
        return reply([
          {
            claim_id: claim,
            invoice_id: null,
            job_id: invoice,
            lecturer_id: actor,
            title: 'Honorarauftrag',
            lecturer_name: 'Ada',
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
        return reply({ items: [], next_cursor: null })
      case 'invoice_history_overview':
        return reply({ totals: [], months: [] })
      case 'assignment_finance_reconciliation':
        return reply({
          claim_id: claim,
          claim_status: 'accepted',
          currency: 'EUR',
          agreed_lecturer: '155.00',
          adjustment_lecturer: '0.00',
          agreed_customer: '300.00',
          contract_margin: '145.00',
          cancellation_compensation: '0.00',
          delivered_minutes: 120,
          recorded_teaching_minutes: 120,
          approved_timesheet_minutes: 120,
          lecturer_invoiced: '0.00',
          lecturer_paid: '0.00',
          lecturer_outstanding: '155.00',
          customer_invoiced: '0.00',
          customer_net_invoiced: '0.00',
          customer_received: '0.00',
          customer_retained: '0.00',
          customer_outstanding: '300.00',
          customer_invoice_id: null,
          customer_invoice_number: null,
          customer_invoice_grouped: false,
          lecturer_invoices: [],
          expenses: [],
        })
      case 'company_invoice_intakes':
        incomingFilters.push(req.postDataJSON().p_status)
        return reply({ items: [intake], next_cursor: null })
      default:
        return route.fallback()
    }
  })
  await signIn(page, ['finance.manage', 'finance.gross.read'])
  await page.goto('/admin/finance/incoming')
  await expect(page.getByRole('button', { name: 'Rechnung prüfen' })).toBeVisible()
  await selectUiOption(page, page.getByLabel('Prüfstatus'), 'Alle')
  await expect.poll(() => incomingFilters).toContain(null)

  await page.goto('/admin/finance/exports')
  await expect(page.getByRole('heading', { name: 'Finanzauswertung exportieren' })).toBeVisible()

  await page.goto('/admin/finance')
  await page.getByRole('button', { name: 'Auftragsabrechnung' }).click()
  await expect(page.getByText('Vereinbartes Honorar')).toBeVisible()
  await expect(page.getByText('Vertragsmarge')).toBeVisible()

  await page.goto('/finance?invoice=new')
  await expect(page.getByRole('heading', { name: 'Rechnung einreichen' })).toBeVisible()

  await page.goto('/assistance?topic=nonexistent-topic')
  await expect(page.locator('#main-content').getByRole('heading', { name: 'Hilfe & Support' })).toBeVisible()
  await expect(page.getByText(/Diese Anleitung gibt es nicht/)).toBeVisible()
  expect(errors).toEqual([])
})

test('admin and management inspect company-set lecturer blocks, filter, lift and set blocks', async ({
  page,
}) => {
  const orgId = '4c78c43d-b19f-4826-9c25-bfed59e2db6a'
  const blockedId = '2f309a93-c7a2-4cc5-bd20-f8c8dfe02476'
  const allowedId = '9bb31000-28f1-4b9e-a23b-d699138beb6e'
  const errors: string[] = []
  const mutations: unknown[] = []
  let rows = [
    { lecturer_id: blockedId, display_name: 'Clara Beispiel', blocked: true, version: 2 },
    { lecturer_id: allowedId, display_name: 'Ben Beispiel', blocked: false, version: 0 },
  ]
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(
          req.postDataJSON().p_lookup === 'roles'
            ? ['management']
            : {
                id: actor,
                active: true,
                display_name: 'Management',
                luminovia_user_id: null,
                bio_de: null,
                bio_en: null,
                phone: null,
                time_zone: 'Europe/Berlin',
              },
        )
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'organisation_directory':
        return reply([
          {
            id: orgId,
            name: 'CBW GmbH',
            country: 'DE',
            city: 'Berlin',
            industry: 'Bildung',
            time_zone: 'Europe/Berlin',
            tags: [],
            archived_at: null,
          },
        ])
      case 'company_lecturer_blocks':
        return reply({ organisation_id: orgId, can_write: true, rows, more: false })
      case 'set_company_lecturer_block': {
        const body = req.postDataJSON()
        mutations.push(body)
        const next = rows.find((item) => item.lecturer_id === body.p_lecturer_id)!
        const updated = { ...next, blocked: body.p_blocked, version: next.version + 1 }
        rows = rows.map((item) => (item.lecturer_id === updated.lecturer_id ? updated : item))
        return reply(updated)
      }
      default:
        return route.fallback()
    }
  })
  await signIn(page, ['organisations.manage'])
  await page.goto('/admin/lecturer-blocks')
  await expect(page.getByRole('heading', { name: 'Dozentensperren' }).first()).toBeVisible()
  await expect(page.getByRole('radio', { name: 'Gesperrt (1)' })).toBeVisible()
  await page.getByRole('radio', { name: 'Gesperrt (1)' }).click()
  await expect(page.getByText(/Clara Beispiel/)).toBeVisible()
  await expect(page.getByText(/Ben Beispiel/)).toHaveCount(0)
  await page.getByRole('button', { name: 'Freigeben' }).click()
  await page.getByRole('button', { name: 'Freigabe bestätigen' }).click()
  await expect(page.getByRole('radio', { name: 'Gesperrt (0)' })).toBeVisible()
  await page.getByRole('radio', { name: 'Alle (2)' }).click()
  await page.getByRole('button', { name: 'Sperren', exact: true }).first().click()
  await page.getByRole('button', { name: 'Sperre bestätigen' }).click()
  await expect(page.getByRole('radio', { name: 'Gesperrt (1)' })).toBeVisible()
  expect(mutations).toEqual([
    { p_organisation_id: orgId, p_lecturer_id: blockedId, p_blocked: false, p_expected_version: 2 },
    { p_organisation_id: orgId, p_lecturer_id: blockedId, p_blocked: true, p_expected_version: 3 },
  ])
  expect(errors).toEqual([])
})

test('developer API docs/swagger, LTI deep-link selection and legacy wiki redirect work', async ({
  page,
}) => {
  const selectionId = 'a55d73c1-2a5b-4a8e-9a4b-6f2f0d92b7aa'
  const errors: string[] = []
  let ltiPublished = false
  const spec = {
    openapi: '3.0.3',
    info: { title: 'Luminovia Test API', version: '1.0.0' },
    paths: {
      '/courses': {
        get: {
          tags: ['Kurse'],
          summary: 'Kurse abrufen',
          parameters: [],
          responses: { '200': { description: 'OK' } },
        },
      },
      '/health/live': {
        get: {
          tags: ['System'],
          summary: 'Status prüfen',
          parameters: [],
          responses: { '200': { description: 'OK' } },
        },
      },
    },
  }
  page.on('pageerror', (error) => errors.push(error.message))
  await page.route('**/api/openapi.json', (route) => route.fulfill({ json: spec }))
  await page.route('**/api/explorer.json', (route) => route.fulfill({ json: spec }))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(['admin'])
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'lti_deep_link_review': {
        const body = req.postDataJSON()
        if (body.p_action === 'publish') ltiPublished = true
        return reply({
          run_id: runId,
          title: 'Interaktives Modul',
          target_uri: 'https://tool.example.invalid/launch/1',
          published: ltiPublished,
          line_item: { label: 'Punktzahl', maximum: 100 },
        })
      }
      default:
        return route.fallback()
    }
  })

  await signIn(page, ['courses.manage'])
  await page.goto('/api/swagger')
  await expect(page.getByRole('heading', { name: 'Swagger UI' })).toBeVisible()
  await expect(page.getByText('/courses')).toBeVisible()
  await page.getByLabel('API-Operationen durchsuchen').fill('health')
  await expect(page.getByText('/health/live')).toBeVisible()
  await expect(page.getByText('/courses')).toHaveCount(0)
  await expect(page.getByRole('button', { name: /Anfrage senden|Ausführen/ })).toHaveCount(0)

  await page.goto('/api/docs')
  await expect(
    page.locator('#main-content').getByRole('heading', { name: 'API-Dokumentation' }),
  ).toBeVisible()
  await expect(page.getByText('/courses')).toBeVisible()

  await page.goto('/lti/selection#' + selectionId)
  await expect(page.getByRole('heading', { name: 'Interaktives Modul' })).toBeVisible()
  await expect(page.getByText('https://tool.example.invalid/launch/1')).toBeVisible()
  await expect(page.getByText('Punktzahl · maximal 100 Punkte')).toBeVisible()
  const publishBtn = page.getByRole('button', { name: 'Auswahl veröffentlichen' })
  await publishBtn.click()
  await expect(page.getByText('Das Lernmaterial ist im Kurs verfügbar.')).toBeVisible()
  await expect(publishBtn).toBeDisabled()
  expect(ltiPublished).toBe(true)

  await page.goto('/wiki?section=help')
  await expect(page).toHaveURL(/\/assistance(?:\?|$)/)
  await expect(page.locator('#main-content').getByRole('heading', { name: 'Hilfe & Support' })).toBeVisible()
  expect(errors).toEqual([])
})
