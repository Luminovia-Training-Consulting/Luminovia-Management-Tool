import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'

test('authorized linked schedule, LMS access and teaching checklist', async ({ page }) => {
  const id = '6f247166-721f-4109-a502-ff50c241f372'
  const job = '6afdc9ab-8c31-47c6-8246-74ae2447e84a'
  const slot = { id: actor, starts_at: '2030-07-08T10:00:00Z', ends_at: '2030-07-08T12:00:00Z' }
  const course = {
    id,
    organisation_id: actor,
    template_id: actor,
    course_sessions: [slot],
    published: false,
    archived_at: null,
    created_at: slot.starts_at,
    time_zone: 'Europe/Berlin',
    delivery_type: 'online',
    venue: null,
    teaching_language: 'de',
    jobs: [{ id: job, status: 'draft', title: 'Kursleitung', company_internal: false }],
    organisations: { name: 'Beispiel GmbH' },
  }
  const content = { title: 'Seminar', description: 'Kapitel 1', exam_required: false }
  const link = 'https://example.invalid/course?access=ok#join'
  const calls: string[] = []
  const unexpected: string[] = []
  page.on('pageerror', (error) => unexpected.push(error.message))
  await page.route('**/backend/**', async (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false })
      case 'calendar_course_runs':
        return reply({ items: [], next_after: null })
      case 'global_calendar_events':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'commission_access':
        return reply({ can_manage_gross: false })
      case 'course_library': {
        const args = req.postData() ? req.postDataJSON() : null
        if (args?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        return reply(
          args?.run
            ? [{ ...course, course_templates: content }]
            : [{ ...course, course_template_summary: content }],
        )
      }
      case 'course_card_readiness':
        return reply([])
      case 'job_detail':
        return reply({ total_amount: null, currency: 'EUR' })
      case 'job_lifecycle':
        expect(req.postDataJSON()).toEqual({ p_job_id: job })
        return reply({
          can_manage: true,
          can_edit: true,
          can_edit_schedule: true,
          version: 4,
          organisation_id: actor,
        })
      case 'manage_job_offer': {
        const data = req.postDataJSON()
        expect(data).toMatchObject({ p_job_id: job, p_expected_version: 4, p_action: 'edit' })
        expect(Object.keys(data.p_payload)).toEqual(['sessions'])
        expect(data.p_payload.sessions[0].starts_at).toBe(slot.starts_at)
        slot.ends_at = data.p_payload.sessions[0].ends_at
        calls.push(path)
        return reply(job)
      }
      case 'installation_capabilities':
        return reply({ edition: 'internal', lms_available: true })
      case 'course_workspace':
        return reply({
          id,
          lms_enabled: true,
          access: {
            lms_enabled: true,
            manager: true,
            staff: true,
            teacher: false,
            client: false,
            learner: false,
          },
          resources: [],
          preparation: [
            {
              id: actor,
              label: 'Vorbereiten',
              client_visible: false,
              version: 5,
              done: calls.includes('course_workspace_action'),
            },
          ],
          meeting_link: {
            url: calls.includes('set_course_meeting_link') ? link : null,
            can_edit: true,
            version: calls.includes('set_course_meeting_link') ? 3 : 2,
          },
        })
      case 'set_course_meeting_link':
        expect(req.postDataJSON()).toEqual({ p_run_id: id, p_url: link, p_expected_version: 2 })
        calls.push(path)
        return reply({ url: link, can_edit: true, company_platform: false, version: 3 })
      case 'course_workspace_action':
        expect(req.postDataJSON()).toEqual({
          p_run_id: id,
          p_action: 'preparation_toggle',
          p_payload: { id: actor, done: true },
          p_expected_version: 5,
        })
        calls.push(path)
        return reply({ id: actor, saved: true })
      default:
        unexpected.push(String(path))
        return reply(null)
    }
  })
  await signIn(page, ['courses.manage', 'jobs.manage'], true)
  const button = (name: string) => page.getByRole('button', { name, exact: true })
  const click = (name: string) => button(name).click()
  if (await button('Navigation öffnen').isVisible()) await click('Navigation öffnen')
  await page.getByRole('link', { name: 'Kurse', exact: true }).click()
  await expect(page).toHaveURL(/\/courses(?:$|\?)/)
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.getByRole('button', { name: /Entwurf.*Seminar|Seminar.*Beispiel GmbH/ }).click()
  await click('Aktionen')
  await page.getByRole('menuitem', { name: 'Kurstermine ändern', exact: true }).click()
  await page.getByLabel('Ende', { exact: true }).fill('2030-07-09T14:30')
  await click('Termine prüfen')
  expect(calls).toEqual([])
  await click('Termine verbindlich übernehmen')
  await page.getByRole('tab', { name: 'Unterricht' }).click()
  await click('LMS-Zugang ändern')
  await page.getByLabel('LMS-Meeting-URL').fill(link)
  await click('LMS-Zugang speichern')
  await expect(page.getByRole('link', { name: 'Online-Kurs öffnen' })).toHaveAttribute('href', link)
  await click('Offen · Vorbereiten')
  await expect(button('Erledigt · Vorbereiten')).toBeVisible()
  expect(calls).toEqual(['manage_job_offer', 'set_course_meeting_link', 'course_workspace_action'])
  expect(unexpected).toEqual([])
})
