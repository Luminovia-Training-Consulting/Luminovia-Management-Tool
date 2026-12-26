import { test, expect, type Page } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { defaultDashboardPreferences } from '../shared/settings/personal-schema'

const orgId = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const runId = '10000000-0000-4000-8000-000000000001'
const lecturerId = '44444444-4444-4444-8444-444444444444'
const participantId = '55555555-5555-4444-8444-555555555555'
const classId = '66666666-6666-4444-8444-666666666666'
const contactId = '77777777-7777-4444-8444-777777777777'
const slotId = '88888888-8888-4444-8444-888888888888'

async function checkNoOverflow(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
}

function attachErrorCollector(page: Page) {
  const errors: string[] = []
  page.on('pageerror', (err) => errors.push(err.message))
  page.on('console', (msg) => {
    if (msg.type() === 'error') errors.push(msg.text())
  })
  return errors
}

test('company self-service hub, exchange link, and /client/finance/accounting header', async ({ page }) => {
  const errors = attachErrorCollector(page)
  const now = new Date().toISOString()
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()!
    const body = req.postDataJSON?.() ?? {}
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: true })
      case 'session_directory':
        return reply(['client'])
      case 'dashboard_preferences':
        return reply(defaultDashboardPreferences)
      case 'job_dashboard':
        return reply({
          open_count: 2,
          assignment_count: 1,
          next_session_count: 3,
          matching: false,
          suggestions: [],
          next_assignments: [],
          management: { drafts: 0, expired: 0, upcoming: 1 },
          as_of: now,
        })
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'organisation_directory':
        return reply(body.p_lookup === 'memberships' ? [{ organisation_id: orgId }] : [])
      case 'client_organisations':
        return reply([{ id: orgId, name: 'Nordlicht GmbH' }])
      case 'company_lecturer_blocks':
        return reply({
          organisation_id: orgId,
          can_write: true,
          rows: [{ lecturer_id: lecturerId, display_name: 'Dr. Clara Muster', blocked: false, version: 0 }],
          more: false,
        })
      case 'company_lecturer_roster':
        return reply({
          can_add: false,
          members: [{ id: lecturerId, display_name: 'Dr. Clara Muster' }],
          candidates: [],
        })
      case 'company_class_directory':
        return reply({
          classes: [{ id: classId, name: 'Klasse Nord', meeting_url: 'https://meet.example.invalid/nord' }],
          contacts: [{ id: contactId, name: 'Erika Kontakt', email: 'erika@example.invalid', phone: '' }],
          contact_id: contactId,
          contact_source: 'company_default',
        })
      case 'company_participant_access':
        return reply({ organisation_id: orgId, standard_enabled: true })
      case 'company_participants':
        return reply([
          {
            user_id: participantId,
            display_name: 'Kim Lernend',
            luminovia_user_id: 'L-42',
            joined_at: now,
            version: 1,
            company_reference: 'REF-42',
            class_id: classId,
            class_name: 'Klasse Nord',
          },
        ])
      case 'request_company_participant_link':
        return reply({ status: 'request_submitted' })
      case 'accounting_access':
      case 'finance_access':
        return reply({ can_manage: false, can_view: true })
      default:
        return reply([])
    }
  })

  await signIn(page, [], true, 'Übersicht', true)
  const quick = page.getByRole('region', { name: 'Schnellzugriffe' })
  await expect(quick.getByRole('link', { name: /Unternehmensverwaltung/ })).toHaveAttribute(
    'href',
    '/companies',
  )
  await expect(quick.getByRole('link', { name: /ZIP\/JSON Import & Export/ })).toHaveAttribute(
    'href',
    '/courses/exchange',
  )
  await expect(quick.getByRole('link', { name: /Leistungsnachweise/ })).toHaveAttribute(
    'href',
    '/delivery?view=evidence',
  )
  await expect(quick.getByRole('link', { name: /Meine Bewertungen/ })).toHaveAttribute('href', '/my-reviews')
  await checkNoOverflow(page)

  await page.goto('/companies')
  await expect(page.getByRole('heading', { name: 'Nordlicht GmbH' })).toBeVisible()
  await expect(page.getByRole('link', { name: /Kursimport & Export/ })).toHaveAttribute(
    'href',
    '/courses/exchange',
  )
  await expect(page.getByText(/Dr\. Clara Muster/).first()).toBeVisible()
  await checkNoOverflow(page)

  await page.getByRole('tab', { name: 'Klassen & Standardkontakt' }).click()
  await expect(page.getByText('Klasse Nord')).toBeVisible()
  await checkNoOverflow(page)

  await page.getByRole('tab', { name: 'Teilnehmende' }).click()
  await expect(page.getByText('Kim Lernend')).toBeVisible()
  await page.getByLabel('Person per Luminovia-ID einladen').fill('LUM-99')
  await page.getByRole('button', { name: 'Einladung senden' }).click()
  await expect(page.getByText('Einladung wurde übermittelt.')).toBeVisible()
  await checkNoOverflow(page)

  await page.goto('/client/finance/accounting')
  await expect(page.getByRole('heading', { name: 'Finanzen', level: 1 })).toBeVisible()
  await checkNoOverflow(page)
  expect(errors).toEqual([])
})

test('lecturer dashboard shows quick actions linking directly to new invoice and readiness', async ({
  page,
}) => {
  const errors = attachErrorCollector(page)
  const now = new Date().toISOString()
  await page.route('**/backend/**', (route) => {
    const path = new URL(route.request().url()).pathname.split('/').pop()!
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: true })
      case 'session_directory':
        return reply(['lecturer'])
      case 'dashboard_preferences':
        return reply(defaultDashboardPreferences)
      case 'teaching_day':
        return reply({ day: now.slice(0, 10), time_zone: 'Europe/Berlin', sessions: [] })
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      default:
        return reply([])
    }
  })

  await signIn(page, [], true, 'Übersicht', true)
  const quick = page.getByRole('region', { name: 'Schnellzugriffe' })
  await expect(quick.getByRole('link', { name: /Rechnung einreichen/ })).toHaveAttribute(
    'href',
    '/finance?invoice=new',
  )
  await expect(quick.getByRole('link', { name: /Kursvorbereitung/ })).toHaveAttribute('href', '/readiness')
  await expect(quick.getByRole('link', { name: /Klassenbuch/ })).toHaveAttribute('href', '/delivery')
  await checkNoOverflow(page)
  expect(errors).toEqual([])
})

test('participant overview panel and modernized tabbed LMS course room', async ({ page }) => {
  const errors = attachErrorCollector(page)
  const now = new Date().toISOString()
  let invitationAccepted = false
  const courseItem = {
    id: runId,
    title: 'TypeScript Praxis',
    time_zone: 'Europe/Berlin',
    lms_enabled: true,
    starts_at: '2026-06-01T08:00:00Z',
    ends_at: '2026-06-02T16:00:00Z',
    organisation_name: 'Nordlicht GmbH',
    instructor_names: ['Dr. Clara Muster'],
    session_count: 4,
    elapsed_session_count: 2,
  }
  await page.route('**/backend/**', (route) => {
    const path = new URL(route.request().url()).pathname.split('/').pop()!
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: true })
      case 'session_directory':
        return reply(['participant'])
      case 'dashboard_preferences':
        return reply(defaultDashboardPreferences)
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'my_company_participant_invitations':
        return reply(
          invitationAccepted
            ? []
            : [
                {
                  organisation_id: orgId,
                  organisation_name: 'Nordlicht GmbH',
                  version: 1,
                  source: 'luminovia_user_id',
                  expires_at: '2027-01-10T10:00:00Z',
                },
              ],
        )
      case 'accept_company_participant_invitation':
        invitationAccepted = true
        return reply({ status: 'accepted', organisation_id: orgId, version: 2 })
      case 'my_course_workspaces':
        return reply({ items: [courseItem], next_cursor: null })
      case 'course_workspace':
        return reply({
          id: runId,
          title: 'TypeScript Praxis',
          description: 'Praxiskurs',
          syllabus: 'Tag 1: Typen',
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
          sessions: [
            { id: slotId, starts_at: now, ends_at: now, can_check_in: false, attendance: 'present' },
          ],
          resources: [],
          preparation: [],
        })
      case 'course_content_studio':
        return reply({
          published_version: 1,
          published_content: { modules: [] },
          can_edit: false,
        })
      case 'course_assignments':
        return reply([])
      case 'course_lti_tools':
        return reply({ can_launch: false, can_manage: false, tools: [] })
      default:
        return reply([])
    }
  })

  await signIn(page, [], true, 'Übersicht', true)
  const overview = page.getByRole('region', { name: 'Mein Lernbereich' })
  await expect(overview.getByRole('heading', { name: 'TypeScript Praxis' })).toBeVisible()
  await expect(overview.getByRole('link', { name: /Meine Bewertungen/ })).toHaveAttribute(
    'href',
    '/my-reviews',
  )
  await expect(overview.getByRole('link', { name: /Chats/ })).toHaveAttribute('href', '/chat')
  await expect(overview.getByRole('link', { name: /Forum/ })).toHaveCount(0)
  await expect(overview.getByText('Offene Unternehmenseinladungen')).toBeVisible()
  await overview.getByRole('button', { name: 'Einladung annehmen' }).click()
  await expect(overview.getByText('Einladung von Nordlicht GmbH wurde angenommen.')).toBeVisible()
  await expect(overview.getByRole('progressbar', { name: '50%' })).toHaveAttribute('aria-valuenow', '2')
  await expect(overview.getByRole('link', { name: 'Aufgaben' })).toHaveAttribute(
    'href',
    `/lms?run=${runId}&section=assignments`,
  )
  await checkNoOverflow(page)

  await page.goto('/lms')
  await expect(page.getByText('1 Kurs auf dieser Seite')).toBeVisible()
  await expect(page.locator('span').filter({ hasText: /^LMS aktiv$/ })).toHaveCount(2)
  await checkNoOverflow(page)

  await page.getByRole('link', { name: 'Unterricht', exact: true }).click()
  const nav = page.getByRole('navigation', { name: 'Lernbereich' })
  await expect(nav.getByRole('link', { name: 'Aufgaben' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Abgaben' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Materialien' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Externe Tools' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'TypeScript Praxis', level: 2 })).toBeVisible()
  await expect(page.locator('#course-assignments')).toHaveCount(0)
  await expect(page.locator('#course-submissions')).toHaveCount(0)
  await checkNoOverflow(page)

  expect(actor).toBeTruthy()
  expect(errors).toEqual([])
})
