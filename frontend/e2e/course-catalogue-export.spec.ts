import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

const orgA = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const orgB = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb'
const runA = '10000000-0000-4000-8000-000000000001'
const runB = '20000000-0000-4000-8000-000000000002'
const tplA = '50000000-0000-4000-8000-000000000001'
const jobA = '80000000-0000-4000-8000-000000000001'
const lecturerId = '44444444-4444-4444-8444-444444444444'
const slotId = '90000000-0000-4000-8000-000000000001'
const starts = '2036-06-10T09:00:00Z'
const ends = '2036-06-10T16:00:00Z'

const runRowA = {
  id: runA,
  template_id: tplA,
  organisation_id: orgA,
  created_at: '2036-01-01T10:00:00Z',
  archived_at: null,
  published: true,
  time_zone: 'Europe/Berlin',
  delivery_type: 'online',
  venue: null,
  teaching_language: 'de',
  organisations: { name: 'Alpha GmbH' },
  course_sessions: [{ id: slotId, starts_at: starts, ends_at: ends }],
  jobs: [
    {
      id: jobA,
      title: 'Alpha Kursauftrag',
      status: 'filled',
      company_internal: false,
      capacity: 1,
      job_claims: [
        {
          status: 'confirmed',
          lecturer_id: lecturerId,
          profiles: { display_name: 'Dr. Clara Muster' },
        },
      ],
    },
  ],
  course_template_summary: { title: 'Alpha Kurs', description: 'Kurs A', exam_required: false },
  course_templates: { title: 'Alpha Kurs', description: 'Kurs A', exam_required: false },
}

const runRowB = {
  ...runRowA,
  id: runB,
  organisation_id: orgB,
  organisations: { name: 'Beta AG' },
  jobs: [
    {
      id: '80000000-0000-4000-8000-000000000002',
      title: 'Beta Fremdkurs',
      status: 'published',
      company_internal: false,
    },
  ],
  course_template_summary: { title: 'Beta Kurs', description: 'Fremd', exam_required: false },
}

const portableA = {
  format: 'luminovia.course',
  version: 1,
  organisation_name: 'Alpha GmbH',
  course: { title: 'Alpha Kurs', topics: [] },
  run: {
    time_zone: 'Europe/Berlin',
    delivery_type: 'online',
    sessions: [{ starts_at: starts, ends_at: ends }],
  },
}

test('admin exports filtered courses and sees direct lecturer message/CV links', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const body = req.postDataJSON?.() ?? {}
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(['admin'])
      case 'organisation_directory':
        return reply([
          {
            id: orgA,
            name: 'Alpha GmbH',
            country: 'DE',
            city: null,
            industry: null,
            time_zone: 'Europe/Berlin',
            tags: [],
            archived_at: null,
          },
        ])
      case 'course_library':
        if (body?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        if (body?.p_lookup === 'templates') return reply([])
        if (body?.run) return reply([runRowA])
        return reply([runRowA, runRowB])
      case 'course_json_export':
        return reply({ ...portableA, materials: [] })
      default:
        return reply([])
    }
  })

  await signIn(page, ['courses.manage', 'jobs.manage', 'organisations.manage'])
  await page.goto('/courses?run=' + runA + '&view=course&section=jobs')
  await expect(page.getByRole('link', { name: 'Dozent:in anschreiben' })).toHaveAttribute(
    'href',
    `/chat?contact=${lecturerId}`,
  )
  await expect(page.getByRole('link', { name: 'Profil & Lebenslauf' })).toHaveAttribute(
    'href',
    `/people/${lecturerId}`,
  )

  await page.goto('/courses')
  await page.getByRole('button', { name: 'Weitere Aktionen' }).click()
  await page.getByRole('button', { name: 'Kurse als JSON exportieren' }).click()
  const dialog = page.getByRole('dialog', { name: 'Kurse als JSON exportieren' })
  await expect(dialog.getByText(/Verwaltungsumfang/)).toBeVisible()
  await expect(dialog.getByText('Aufträge einbeziehen')).toBeVisible()
  await expect(dialog.getByText('2 Kurse')).toBeVisible()
  await selectUiOption(
    page,
    dialog.getByRole('combobox', { name: 'Auswahlmodus' }),
    'Einzelne Einträge auswählen',
  )
  await dialog.getByRole('checkbox', { name: /Alpha Kurs/ }).click()
  const pending = page.waitForEvent('download')
  await dialog.getByRole('button', { name: /JSON herunterladen \(1\)/ }).click()
  const download = await pending
  expect(download.suggestedFilename()).toContain('Alpha Kurs')
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
  expect(errors).toEqual([])
})

test('company role exports only own company courses without internal pricing toggles', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', (err) => errors.push(err.message))
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const body = req.postDataJSON?.() ?? {}
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(['client'])
      case 'organisation_directory':
        return reply([{ organisation_id: orgA }])
      case 'client_organisations':
        return reply([{ id: orgA, name: 'Alpha GmbH' }])
      case 'course_library':
        if (body?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        if (body?.p_lookup === 'export') return reply(portableA)
        if (body?.p_lookup === 'templates') return reply([])
        return reply([runRowA])
      default:
        return reply([])
    }
  })

  await signIn(page, [])
  await page.goto('/courses')
  await page.getByRole('button', { name: 'Weitere Aktionen' }).click()
  await page.getByRole('button', { name: 'Kurse als JSON exportieren' }).click()
  const dialog = page.getByRole('dialog', { name: 'Kurse als JSON exportieren' })
  await expect(dialog.getByText('Nur Kurse deines Unternehmens ohne interne Preisdaten.')).toBeVisible()
  await expect(dialog.getByText('Planungsbudget einbeziehen')).toHaveCount(0)
  await expect(dialog.getByText('Aufträge einbeziehen')).toHaveCount(0)
  const pending = page.waitForEvent('download')
  await dialog.getByRole('button', { name: /JSON herunterladen \(1\)/ }).click()
  expect((await pending).suggestedFilename()).toContain('Alpha Kurs')
  expect(errors).toEqual([])
})

test('lecturer role exports only own confirmed courses without templates or fees', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', (err) => errors.push(err.message))
  const ownRun = {
    ...runRowA,
    jobs: [{ ...runRowA.jobs[0], own_claim: [{ lecturer_id: actor }] }],
  }
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const body = req.postDataJSON?.() ?? {}
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'session_directory':
        return reply(['lecturer'])
      case 'course_library':
        if (body?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        return reply(body?.run ? [ownRun] : [ownRun, runRowB])
      case 'course_workspace':
        return reply({
          id: runA,
          title: 'Alpha Kurs',
          description: 'Nur eigener Kurs',
          syllabus: 'Tag 1',
          time_zone: 'Europe/Berlin',
          delivery_type: 'online',
          ended: false,
          sessions: [{ starts_at: starts, ends_at: ends }],
        })
      default:
        return reply([])
    }
  })

  await signIn(page, [])
  await page.goto('/courses')
  await page.getByRole('button', { name: 'Weitere Aktionen' }).click()
  await page.getByRole('button', { name: 'Kurse als JSON exportieren' }).click()
  const dialog = page.getByRole('dialog', { name: 'Kurse als JSON exportieren' })
  await expect(
    dialog.getByText('Nur deine eigenen bestätigten Kurse ohne Honorar- oder Fremddaten.'),
  ).toBeVisible()
  await expect(dialog.getByText('Kursvorlagen')).toHaveCount(0)
  await expect(dialog.getByText('Planungsbudget einbeziehen')).toHaveCount(0)
  const pending = page.waitForEvent('download')
  await dialog.getByRole('button', { name: /JSON herunterladen \(1\)/ }).click()
  expect((await pending).suggestedFilename()).toContain('Alpha Kurs')
  expect(errors).toEqual([])
})
