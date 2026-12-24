import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

const org = '4feb9bf8-a954-4a56-886a-2862c55de1b9'
const run = '422ea726-c6b6-49e9-988d-423a49b54961'
const job = '8ac8c0d8-c226-4fee-803c-ba327de57896'
const template = '219bb0d8-15dc-4ff7-acb0-1c8bffc1505b'
const company = {
  id: org,
  name: 'CBW GmbH',
  country: 'DE',
  city: null,
  industry: null,
  time_zone: 'Europe/Berlin',
  tags: [],
  archived_at: null,
}
const sample = {
  format: 'luminovia.course',
  version: 1,
  course: { title: 'Grundlagen der Planung', topics: [] },
  run: {
    time_zone: 'Europe/Berlin',
    delivery_type: 'online',
    delivery: {
      defaults: { mode: 'online', meeting_platform: 'teams' },
      overrides_enabled: false,
      overrides: [],
    },
    sessions: [{ starts_at: '2038-01-19T09:00:00Z', ends_at: '2038-01-19T12:00:00Z' }],
  },
  offer: {
    linked_course: true,
    title: 'Grundlagen der Planung',
    audience: 'marketplace',
    publication: 'draft',
    terms: 'Einführung',
    pricing: { basis: 'gross', amount: 250, total_amount: 250, rate_unit: 'fixed_total', currency: 'EUR' },
  },
  materials: [],
}

test('reviews a portable course before any upload, imports draft and exports it', async ({ page }, info) => {
  const failures: string[] = []
  const calls: Record<string, unknown>[] = []
  let checked = false,
    uploads = 0
  const real = process.env.LV_TEST_COURSE_ZIP
  const expected = real ? 3 : 1
  page.on('pageerror', (err) => failures.push(err.message))
  await page.route('**/backend/**', async (route) => {
    const request = route.request()
    const name = new URL(request.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    if (name === 'session_directory') return reply(['admin'])
    if (name === 'organisation_directory') return reply([company])
    if (name === 'course_json_batch_existing') {
      const { p_items } = request.postDataJSON()
      expect(p_items).toHaveLength(2 * expected)
      for (const entry of p_items)
        expect(Object.keys(entry).sort()).toEqual(['key', 'kind', 'organisation_id', 'sessions', 'title'])
      checked = true
      return reply({})
    }
    if (name === 'files') {
      uploads++
      expect(request.headers()['content-type']).toContain('multipart/form-data')
      return reply({
        document: {
          id: crypto.randomUUID(),
          current_version_id: crypto.randomUUID(),
          status: 'clean',
          kind: 'material',
          scope: 'personal',
          owner_id: actor,
        },
      })
    }
    if (name === 'import_course_json_batch_item') {
      const body = request.postDataJSON()
      calls.push(body)
      expect(body.p_publish).toBe(false)
      expect(body.p_organisation_id).toBe(org)
      expect(body.p_create_copy).toBe(false)
      if (real) {
        expect(body.p_payload.materials).toEqual([])
      }
      return reply({ template_id: template, course_run_id: run, job_id: job, published: false })
    }
    if (name === 'course_library')
      return reply([
        {
          id: run,
          template_id: template,
          organisation_id: org,
          created_at: '2026-01-01T10:00:00Z',
          archived_at: null,
          published: false,
          time_zone: 'Europe/Berlin',
          venue: null,
          delivery_type: 'online',
          teaching_language: null,
          organisations: { name: company.name },
          course_sessions: [],
          jobs: [],
          course_template_summary: { title: sample.course.title, description: null, exam_required: false },
        },
      ])
    if (name === 'course_json_export') {
      expect(request.postDataJSON().p_run_id).toBe(run)
      return reply(sample)
    }
    return reply([])
  })
  await signIn(page, ['courses.manage', 'jobs.manage', 'organisations.manage'])
  await page.goto('/courses/exchange')
  const picker = page.getByLabel('Kursdateien auswählen')
  await expect(picker).toBeVisible()
  await picker.setInputFiles(
    real ?? { name: 'kurs.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(sample)) },
  )
  await expect(page.getByText('Geprüft', { exact: true })).toHaveCount(expected)
  expect(checked).toBe(true)
  expect(uploads).toBe(0)
  expect(calls).toHaveLength(0)
  await expect(page.getByText(/Der Besprechungslink ist privat/)).toHaveCount(expected)
  await expect(page.getByRole('option', { name: 'Auftrag veröffentlichen' })).toHaveCount(0)
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
  if (!real) await page.screenshot({ path: info.outputPath('exchange.png'), fullPage: true })
  await page.getByRole('button', { name: /Einträge? importieren|Eintrag importieren/ }).click()
  await expect(page.locator('span').getByText('Importiert', { exact: true })).toHaveCount(expected)
  expect(calls).toHaveLength(expected)
  expect(new Set(calls.map((c) => c.p_request_id)).size).toBe(expected)
  expect(uploads).toBe(0)
  await page.getByRole('button', { name: 'Export öffnen' }).click()
  await selectUiOption(
    page,
    page.getByRole('combobox', { name: 'Eintrag', exact: true }),
    sample.course.title,
    { timeout: 6500 },
  )
  const pending = page.waitForEvent('download')
  await page.getByRole('button', { name: 'JSON herunterladen' }).click()
  const download = await pending
  expect(download.suggestedFilename()).toContain('Grundlagen')
  expect(failures).toEqual([])
})
