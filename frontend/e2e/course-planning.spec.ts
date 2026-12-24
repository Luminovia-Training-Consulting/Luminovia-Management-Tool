import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

test('template → conflicting preview → reviewed series → interrupted deletion', async ({ page }) => {
  const id = '6f247166-721f-4109-a502-ff50c241f372'
  const other = '6afdc9ab-8c31-47c6-8246-74ae2447e84a'
  const company = 'b090ea26-3499-494e-a5c6-bb70c3c4b90d'
  const operation = 'b090ea26-3499-494e-a5c6-bb70c3c4b90e'
  const receipt = { kind: 'course_run', id, operation_id: operation }
  const template = {
    id: actor,
    title: 'Kursplanung',
    description: 'Kapitel 1',
    prerequisites: null,
    syllabus: null,
    exam_required: false,
    archived_at: null,
    owner_organisation_id: null,
    building_block_source_id: null,
    building_block_id: null,
    course_template_topics: [],
  }
  const writes: string[] = []
  const unexpected: string[] = []
  const previews: unknown[] = []
  let exists = false
  let created = false
  let removed = false
  page.on('pageerror', (error) => unexpected.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'global_calendar_events':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'calendar_course_runs':
        return reply({ items: [], next_after: null })
      case 'access':
        return reply({ can_admin: true, kinds: ['course_template', 'course_run'] })
      case 'operations':
        return reply({ items: [] })
      case 'organisation_directory':
        return reply([
          {
            id: company,
            name: 'Beispiel GmbH',
            country: null,
            city: null,
            industry: null,
            time_zone: null,
            tags: [],
            archived_at: null,
          },
        ])
      case 'save_course_template': {
        expect(req.headers()['x-luminovia-editor']).toBe('course-v1')
        expect(req.postDataJSON()).toMatchObject({
          p_id: null,
          p_payload: { title: template.title, description: template.description, topic_ids: [] },
        })
        writes.push(path)
        exists = true
        return reply(actor)
      }
      case 'course_template_planning_budget':
        return reply(null)
      case 'course_library': {
        const args = req.postData() ? req.postDataJSON() : null
        if (args?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        if (args?.p_lookup === 'templates') return reply(exists ? [template] : [])
        if (!created || removed) return reply([])
        const slot = { id: actor, starts_at: '2030-07-08T10:00:00Z', ends_at: '2030-07-08T12:00:00Z' }
        const run = {
          id,
          template_id: actor,
          organisation_id: company,
          course_sessions: [slot],
          published: false,
          archived_at: null,
          created_at: slot.starts_at,
          time_zone: 'Europe/Berlin',
          delivery_type: 'online',
          venue: null,
          teaching_language: 'de',
          jobs: [],
          organisations: { name: 'Beispiel GmbH' },
        }
        return reply(
          args?.run
            ? [{ ...run, course_templates: template }]
            : [{ ...run, course_template_summary: template }],
        )
      }
      case 'course_card_readiness':
        return reply([])
      case 'training_venue_directory':
        expect(req.postDataJSON()).toEqual({ p_organisation_id: company })
        return reply([])
      case 'training_delivery_view':
      case 'save_training_delivery': {
        const saved = path === 'save_training_delivery'
        const defaults = saved
          ? { mode: 'online', meeting_platform: 'teams', meeting_url: 'https://example.invalid/course' }
          : { mode: 'online' }
        const custom = saved ? { meeting_url: 'https://example.invalid/session' } : null
        if (saved) {
          expect(req.postDataJSON()).toEqual({
            p_course_run_id: id,
            p_expected_revision: 0,
            p_payload: { defaults, overrides_enabled: true, overrides: { [actor]: custom } },
          })
          writes.push(path)
        } else expect(req.postDataJSON()).toEqual({ p_course_run_id: id })
        return reply({
          organisation_id: company,
          revision: saved ? 1 : 0,
          can_edit: true,
          overrides_enabled: saved,
          defaults,
          sessions: [
            {
              id: actor,
              starts_at: '2030-07-08T10:00:00Z',
              ends_at: '2030-07-08T12:00:00Z',
              effective: saved ? { ...defaults, ...custom } : null,
              override: custom,
            },
          ],
        })
      }
      case 'plan_course_series': {
        const { p_request_id, ...data } = req.postDataJSON()
        expect(data).toMatchObject({ p_template_id: actor, p_organisation_id: company })
        if (p_request_id === null) {
          previews.push(data)
          return reply({
            run_ids: [],
            conflicts: previews.length === 1 ? [{ run_no: 2, session_no: 1, reason: 'room' }] : [],
          })
        }
        expect(p_request_id).toMatch(/^[a-f0-9-]{36}$/)
        expect(data).toEqual(previews[1])
        writes.push(path)
        created = true
        return reply({ run_ids: [id, other], conflicts: [] })
      }
      case 'preview':
        expect(req.postDataJSON()).toEqual({ kind: 'course_run', id })
        return reply({
          kind: 'course_run',
          id,
          plan_id: other,
          can_confirm: true,
          label: 'Kursplanung',
          expires_at: '2099-01-01T10:00:00Z',
          blockers: [],
          counts: { 'public.course_runs': 1, 'public.course_sessions': 1 },
        })
      case 'confirm':
        expect(req.postDataJSON()).toMatchObject({ plan_id: other, confirmation: 'DELETE' })
        writes.push(path)
        removed = true
        return reply({ ...receipt, status: 'pending' })
      case operation:
        expect(req.method()).toBe('POST')
        writes.push('resume')
        return reply({ ...receipt, status: 'completed' })
      default:
        unexpected.push(String(path))
        return reply(null)
    }
  })
  await signIn(page)
  const button = (name: string) => page.getByRole('button', { name, exact: true })
  const click = (name: string) => button(name).click()
  if (await button('Navigation öffnen').isVisible()) await click('Navigation öffnen')
  await page.getByRole('link', { name: 'Vorlagen', exact: true }).click()
  await expect(page).toHaveURL(/\/templates(?:$|\?)/)
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await click('Vorlage anlegen')
  await page.getByLabel('Titel', { exact: true }).fill(template.title)
  await page.getByLabel('Beschreibung', { exact: true }).fill(template.description)
  await click('Speichern')
  await page.getByRole('button', { name: /^Kursplanung/ }).click()
  await click('Kursserie planen')
  await selectUiOption(page, page.getByRole('combobox', { name: 'Firma', exact: true }), 'Beispiel GmbH')
  await click('Termine prüfen')
  await expect(page.getByText(/Raum belegt/)).toBeVisible()
  await expect(button('Serie anlegen')).toBeDisabled()
  await click('Anpassen')
  await selectUiOption(page, page.getByRole('combobox', { name: 'Abstand in Wochen' }), '2')
  await click('Termine prüfen')
  await expect(button('Serie anlegen')).toBeEnabled()
  expect(writes).toEqual(['save_course_template'])
  await click('Serie anlegen')
  await expect(page.getByText('Kapitel 1', { exact: true })).toBeVisible()
  await page.getByRole('tab', { name: 'Ort & Zugang' }).click()
  await expect(page).toHaveURL(/section=delivery/)
  await click('Ort und Meeting-Link einrichten')
  await selectUiOption(page, page.getByRole('combobox', { name: 'Online-Plattform' }), 'Microsoft Teams')
  await page.getByLabel('Meeting-URL', { exact: true }).fill('https://example.invalid/course')
  await click('Einzeltermine anpassen')
  await page.getByLabel('Meeting-URL', { exact: true }).last().fill('https://example.invalid/session')
  await click('Durchführung speichern')
  await expect(page.getByRole('link', { name: 'Meeting öffnen' })).toHaveAttribute(
    'href',
    'https://example.invalid/session',
  )
  await click('Aktionen')
  await page.getByRole('menuitem', { name: 'Durchführung löschen', exact: true }).click()
  await click('Löschumfang bestätigen')
  await expect(button('Jetzt endgültig löschen')).toBeDisabled()
  await page.getByLabel('Zur Bestätigung DELETE eingeben').fill('DELETE')
  await click('Jetzt endgültig löschen')
  await click('Löschvorgang fortsetzen')
  await expect(page.getByText('Durchführung gelöscht.')).toBeVisible()
  expect(writes).toEqual([
    'save_course_template',
    'plan_course_series',
    'save_training_delivery',
    'confirm',
    'resume',
  ])
  expect(unexpected).toEqual([])
})
