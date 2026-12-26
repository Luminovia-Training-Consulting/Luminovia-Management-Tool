import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'

test('private appointment, course detail and calendar round trip', async ({ page }) => {
  const id = '6f247166-721f-4109-a502-ff50c241f372'
  const created = '6afdc9ab-8c31-47c6-8246-74ae2447e84a'
  const slot = { id: actor, starts_at: '2030-07-08T10:00:00Z', ends_at: '2030-07-08T12:00:00Z' }
  const course = {
    id,
    organisation_id: actor,
    course_sessions: [slot],
    published: true,
    archived_at: null,
    created_at: slot.starts_at,
    time_zone: 'Europe/Berlin',
    delivery_type: 'online',
    venue: null,
    teaching_language: 'de',
    jobs: [{ id: created, status: 'published', title: 'Kursleitung', company_internal: false }],
    organisations: { name: 'Beispiel GmbH' },
  }
  const content = { title: 'Planungsseminar', description: 'Kapitel 1', exam_required: false }
  const writes: string[] = []
  let monthReads = 0
  let colors = {
    version: 0,
    personal_event_color: '#DCE9F8',
    assignment_event_color: '#DCE9F8',
    customer_event_color: '#DCE9F8',
  }
  const unexpected: string[] = []
  let details = 0
  let lms = true
  let materialReads = 0
  let personal: Record<string, unknown> | undefined
  page.on('pageerror', (error) => unexpected.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'get_my_calendar_color_preferences':
        return reply(colors)
      case 'save_my_calendar_color_preferences':
        expect(req.postDataJSON()).toMatchObject({ p_expected_version: 0, p_personal_event_color: '#E1EDDA' })
        colors = { ...colors, version: 1, personal_event_color: '#E1EDDA' }
        return reply(colors)
      case 'create_my_personal_event_series':
        expect(req.postDataJSON().p_occurrences).toHaveLength(4)
        writes.push('series')
        return reply({ series_id: id, created: 4 })
      case 'personal_calendar_window':
        return reply({
          items: req.postDataJSON().p_kind === 'personal' && personal ? [personal] : [],
          has_more: false,
        })
      case 'apply_json_calendar_commands': {
        const { p_payload } = req.postDataJSON()
        const action = p_payload.operations[0]
        expect(p_payload.scope).toBe('personal')
        writes.push(action.action)
        if (action.action === 'create')
          personal = { ...action.values, id: created, user_id: actor, edit_version: 1 }
        if (action.action === 'update') {
          expect(action).toEqual({
            id: created,
            expected_version: 1,
            action: 'update',
            values: { title: 'Geändert' },
          })
          personal = { ...personal, ...action.values, edit_version: 2 }
        }
        if (action.action === 'delete') {
          expect(action).toEqual({ id: created, expected_version: 2, action: 'delete' })
          personal = undefined
        }
        return reply({
          scope: 'personal',
          results: [{ action: action.action, id: created, version: personal?.edit_version ?? null }],
        })
      }
      case 'calendar_course_runs': {
        const body = req.postDataJSON() as { p_from?: string; p_to?: string } | null
        const from = body?.p_from ? Date.parse(body.p_from) : Number.NaN
        const to = body?.p_to ? Date.parse(body.p_to) : Number.NaN
        const hasRange = Number.isFinite(from) && Number.isFinite(to)
        const mid = hasRange ? new Date((from + to) / 2).toISOString() : ''
        if (mid.startsWith('2030-07')) monthReads++
        const overlaps = hasRange && Date.parse(slot.starts_at) < to && Date.parse(slot.ends_at) > from
        return reply({
          items: overlaps
            ? [{ ...course, course_templates: content, lecturers: [{ display_name: 'Beispielperson' }] }]
            : [],
          next_after: null,
        })
      }
      case 'global_calendar_events':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: lms })
      case 'course_workspace':
        expect(req.postDataJSON()).toEqual({
          p_projection: materialReads === 1 ? 'browser' : 'browser_compact',
          p_run_id: id,
        })
        materialReads++
        return reply({
          id,
          share_options: materialReads === 2 ? [{ id: actor, version: 2, name: 'Lernhilfe.pdf' }] : [],
          lms_enabled: false,
          access: {
            lms_enabled: false,
            staff: true,
            manager: true,
            teacher: false,
            learner: false,
            client: false,
          },
          resources: [
            {
              id: created,
              version: 1,
              version_id: actor,
              name: 'Lehrplan.pdf',
              sha256: 'f'.repeat(64),
              ownership_kind: 'staff',
              category: 'material',
              audience: 'staff',
              acknowledged: false,
              can_remove: true,
            },
          ],
        })
      case 'course_workspace_action':
        expect(req.postDataJSON()).toEqual({
          p_run_id: id,
          p_action: 'resource_share',
          p_expected_version: 0,
          p_payload: { audience: 'participants', category: 'material', version_id: actor },
        })
        writes.push(path)
        return reply({ id: created })
      case 'course_library': {
        const args = req.postData() ? req.postDataJSON() : null
        if (args?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        if (args?.run) {
          details++
          return reply([{ ...course, course_templates: content }])
        }
        return reply([{ ...course, course_template_summary: content }])
      }
      case 'course_card_readiness':
        return reply([])
      case 'job_detail':
        return reply({ total_amount: null, currency: 'EUR' })
      case 'dashboard_preferences':
        return reply({
          widget_order: ['teaching_day', 'activity', 'contracts', 'files', 'followups'],
          hidden_widgets: [],
          version: 0,
        })
      case 'course_scorm_packages':
      case 'course_h5p_packages':
        return reply({ can_publish: false, can_complete: false, packages: [] })
      case 'session_directory': {
        const lookup = req.postDataJSON()?.p_lookup
        if (lookup === 'roles') return reply([])
        if (lookup === 'profile')
          return reply({
            id: actor,
            active: true,
            display_name: 'Test',
            luminovia_user_id: null,
            bio_de: null,
            bio_en: null,
            phone: null,
            time_zone: 'Europe/Berlin',
          })
        return reply([])
      }
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      default:
        unexpected.push(String(path))
        return reply(null)
    }
  })
  await signIn(page, undefined, true)
  await page.getByRole('link', { name: 'Zum Kalender' }).click()
  await expect(page).toHaveURL(/\/calendar(?:$|\?)/)
  const click = (name: string) => page.getByRole('button', { name, exact: true }).click()
  await click('Privater Termin')
  await page.getByLabel('Titel', { exact: true }).fill('Vorbereitung')
  await click('Speichern')
  await page.getByRole('button', { name: /Privat.*Vorbereitung/ }).click()
  await click('Termin bearbeiten')
  await page.getByLabel('Titel', { exact: true }).fill('Geändert')
  await click('Speichern')
  await page.getByRole('button', { name: /Privat.*Geändert/ }).click()
  await click('Termin bearbeiten')
  await click('Löschen')
  expect(writes).toEqual(['create', 'update'])
  await click('Löschen bestätigen')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  expect(writes).toEqual(['create', 'update', 'delete'])
  await click('Kurse & Veranstaltungen')
  await expect(page).toHaveURL(/scope=courses/)
  await page.getByLabel('Startdatum auswählen').fill('2030-07-08')
  await page.getByRole('link', { name: /Planungsseminar/ }).click()
  await expect(page.getByRole('tabpanel', { name: 'Übersicht' }).getByText('Kapitel 1')).toBeVisible()
  expect(details).toBe(1)
  expect(materialReads).toBe(0)
  await page.getByRole('tab', { name: 'Materialien' }).click()
  await expect(page.getByText('Lehrplan.pdf')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Lehrplan.pdf herunterladen' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Als gelesen markieren' })).toHaveCount(0)
  await click('Geprüfte Datei auswählen')
  await selectUiOption(
    page,
    page.getByRole('combobox', { name: 'Geprüfte Version' }),
    'Lernhilfe.pdf · Version 2',
  )
  await selectUiOption(page, page.getByRole('combobox', { name: 'Sichtbar für' }), 'Teilnehmende')
  await click('Version freigeben')
  await expect(page.getByText('Datei freigegeben.')).toBeVisible()
  await expect(page.getByText('Lehrplan.pdf')).toBeVisible()
  expect(writes.at(-1)).toBe('course_workspace_action')
  await page.getByRole('tab', { name: /Aufträge/ }).click()
  await expect(page.getByRole('link', { name: 'Auftrag öffnen' })).toHaveAttribute(
    'href',
    '/jobs?job=' + created,
  )
  lms = false
  await page.getByRole('tab', { name: 'Materialien' }).click()
  await expect(page.getByText(/LMS ist für (diese Installation|diesen Kurs) deaktiviert/)).toBeVisible()
  expect(materialReads).toBe(4)
  await page.getByRole('tab', { name: /Termine/ }).click()
  await page.getByRole('link', { name: /Im Kalender anzeigen/ }).click()
  await expect(page).toHaveURL(/\/calendar(?:$|\?)/)
  await expect(page.getByRole('button', { name: 'Kursfilter entfernen' })).toBeVisible()
  await expect(page.getByLabel('Startdatum auswählen')).toHaveValue('2030-07-08')
  await page.getByRole('searchbox').fill('Beispielperson')
  await expect(page.getByRole('link', { name: /Planungsseminar/ })).toBeVisible()
  await click('Monatsansicht')
  await expect(page.getByRole('button', { name: '2030-07-08 · 1 Termin' })).toBeVisible()
  const reads = monthReads
  await click('2030-07-09 · 0 Termine')
  await expect(page.getByText('Keine passenden Termine an diesem Tag.')).toBeVisible()
  await click('2030-07-08 · 1 Termin')
  // Exactly one appointment on the day opens its detail with a link to the course.
  const courseLink = page.getByRole('link', { name: 'Zum Kurs', exact: true })
  await expect(courseLink).toBeVisible()
  await expect(courseLink).toHaveAttribute('href', /\/courses\?run=.*view=course/)
  const dialog = page.getByRole('dialog')
  if (await dialog.isVisible()) {
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
  } else {
    await click('Details: Planungsseminar')
    await expect(courseLink).toBeVisible()
  }
  await click('2030-07-09 · 0 Termine')
  await expect(courseLink).toHaveCount(0)
  expect(monthReads).toBe(reads)
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await click('Kalenderoptionen')
  await click('Kalenderfarben')
  await selectUiOption(page, page.getByRole('combobox', { name: 'Private Termine' }), { label: 'Mint' })
  await click('Farben speichern')
  await expect(page.getByText('Kalenderfarben gespeichert.')).toBeVisible()
  await page.keyboard.press('Escape')
  await click('Meine Termine')
  await click('Privater Termin')
  await page.getByLabel('Titel', { exact: true }).fill('Wöchentliches Treffen')
  await selectUiOption(page, page.getByRole('combobox', { name: 'Wiederholung' }), 'Wöchentlich')
  await click('Serie prüfen')
  expect(writes).not.toContain('series')
  await click('Serie speichern')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  expect(writes).toContain('series')
  expect(unexpected).toEqual([])
})
