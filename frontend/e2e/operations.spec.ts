import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'

test('read scoped queues, inspect taxonomy and follow up on a task without a write', async ({ page }) => {
  const unexpected: string[] = []
  page.on('pageerror', (err) => unexpected.push(err.message))
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()!
    const reply = (json: unknown) => route.fulfill({ json })
    const title = 'Nachweise prüfen',
      zone = 'Europe/Berlin'
    switch (path) {
      case 'personal_calendar_window':
        return reply({ items: [], has_more: false, next_cursor: null })
      case 'session_directory':
        return reply(
          req.postDataJSON().p_lookup === 'roles'
            ? ['admin']
            : {
                id: actor,
                display_name: 'Test',
                active: true,
                phone: null,
                time_zone: zone,
                bio_de: null,
                bio_en: null,
                luminovia_user_id: null,
              },
        )
      case 'taxonomy_catalogue':
        return reply([
          {
            id: actor,
            label_de: 'Holzbearbeitung',
            label_en: 'Woodworking',
            kind: 'topic',
            version: 2,
            aliases: ['Holz'],
            description_de: '',
            description_en: '',
            archived_at: null,
            parent_id: null,
            related_courses: [],
          },
        ])
      case 'work_tasks':
        return reply({ can_manage: true, items: [], assignees: [], templates: [] })
      case 'course_closeout_followups':
        return reply({
          items: [
            { id: actor, title, course_title: 'Werkstatt', time_zone: zone, due_at: null, state: 'open' },
          ],
          next_cursor: null,
        })
      case 'course_closeout_followup':
        return reply({
          course_run_id: actor,
          title,
          time_zone: zone,
          due_at: null,
          state: 'open',
          version: 7,
          can_update: false,
        })
      case 'control_center':
        return reply({
          from: req.postDataJSON().p_from,
          until: req.postDataJSON().p_until,
          time_zone: zone,
          requests: [],
          unstaffed: [],
          overdue_tasks: [],
          cancellations: [],
          missing_documents: [{ id: actor, title: 'Kursunterlagen' }],
          contracts_expiring: [],
          qualifications_expiring: [],
          quality: [],
          preparation: [],
        })
      case 'course_start_planning':
        return reply({ can_manage: false, staff: [], items: [] })
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      default:
        unexpected.push(path)
        return reply(null)
    }
  })
  await signIn(page, ['jobs.manage', 'courses.manage', 'taxonomy.manage'])
  await page.goto('/topics')
  await expect(page.getByRole('heading', { name: /Holzbearbeitung/ })).toBeVisible()
  await page.getByText('JSON-Import und Export', { exact: true }).click()
  await expect(page.getByRole('button', { name: 'JSON 1–1' })).toBeVisible()
  await page.goto('/workbench')
  await page.getByRole('tab', { name: 'Kursabschluss' }).click()
  await page.getByRole('link', { name: /Nachweise prüfen/ }).click()
  await expect(page.getByRole('heading', { name: 'Nachweise prüfen' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Als erledigt markieren' })).toHaveCount(0)
  await page.goto('/control-center')
  await expect(page.getByRole('link', { name: 'Kursunterlagen' })).toBeVisible()
  await expect(page.getByText('Keine anstehenden Kursstarts.')).toBeVisible()
  expect(unexpected).toEqual([])
})
