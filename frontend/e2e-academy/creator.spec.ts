import { test, expect } from '@playwright/test'
import { signInAcademy } from './academy-login'
const id = '02cf61e1-98ab-41e0-b2ab-4bd33c59bc55'
const org = 'eafc64db-de0d-44cc-af22-1318245cf84d'
const key = '86027c97-4536-4518-878d-37aaf37a3c30'
test('resume an academy course draft, create, review and publish', async ({ page }) => {
  page.setDefaultTimeout(9000)
  const requests: string[] = []
  let published = false
  const draft = {
    id: key,
    title: 'Kursplanung',
    revision: 4,
    updated_at: '2025-01-03T11:00:00Z',
    state: 'editing',
    course_run_id: null,
    next_action: null,
    payload: {
      run: {
        organisation_id: org,
        template_id: '',
        venue: '',
        delivery_type: 'online',
        archived: false,
        time_zone: 'Europe/Berlin',
        sessions: [{ starts_at: '2030-07-08T10:00', ends_at: '2030-07-08T12:00' }],
      },
      content: {
        title: 'Kursplanung',
        description: 'Kapitel 1',
        prerequisites: '',
        syllabus: '',
        archived: false,
        topic_ids: [],
      },
    },
  }
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'my_course_workspaces':
        return reply({ items: [], next_cursor: null })
      case 'academy_course_draft_options':
        return reply({ organisations: [{ id: org, name: 'Test GmbH' }], templates: [] })
      case 'course_creator_drafts':
        return reply([draft])
      case 'course_creator_draft_action': {
        const body = req.postDataJSON()
        requests.push(body.p_action)
        if (body.p_action === 'save') {
          expect(body.p_expected_revision).toBe(4)
          return reply({ ...draft, revision: 5, payload: body.p_payload })
        }
        expect(body).toMatchObject({
          p_action: 'create_course',
          p_draft_id: key,
          p_expected_revision: 5,
          p_payload: {
            content: { title: 'Kurstest' },
            run: {
              organisation_id: org,
              sessions: [{ starts_at: '2030-07-08T08:00:00.000Z', ends_at: '2030-07-08T10:00:00.000Z' }],
            },
            next_action: 'course',
          },
        })
        return reply({
          ...draft,
          revision: 6,
          payload: null,
          course_run_id: id,
          state: 'created',
          next_action: 'course',
        })
      }
      case 'course_workspace':
        return reply({
          id,
          title: 'Kurstest',
          time_zone: 'Europe/Berlin',
          lms_enabled: true,
          access: {
            lms_enabled: true,
            manager: true,
            staff: true,
            teacher: false,
            client: false,
            learner: false,
          },
          sessions: [],
          resources: [],
        })
      case 'academy_course_publication':
        return reply({ published, capacity: published ? 12 : null })
      case 'academy_publish_course':
        expect(req.postDataJSON()).toEqual({ p_course_id: id, p_capacity: 12 })
        requests.push(path)
        published = true
        return reply({ published: true, capacity: 12 })
      default:
        return route.fulfill({ status: 403, json: { code: '42501' } })
    }
  })
  await signInAcademy(page, true)
  await page.goto('/courses?creator=' + key)
  await page.getByLabel('Kurstitel').fill('Kurstest')
  const click = (name: string) => page.getByRole('button', { name, exact: true }).click()
  await click('Entwurf speichern')
  await expect(page.getByText('Entwurf gespeichert', { exact: true })).toBeVisible()
  await click('Weiter')
  await click('Weiter')
  await click('Kurs anlegen')
  await click('Veröffentlichung und Termine')
  await page.getByLabel('Teilnahmeplätze').fill('12')
  await click('Angaben prüfen')
  expect(requests).toEqual(['save', 'create_course'])
  await click('Kurs veröffentlichen')
  await expect.poll(() => published).toBe(true)
  expect(requests).toEqual(['save', 'create_course', 'academy_publish_course'])
})
