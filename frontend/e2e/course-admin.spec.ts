import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
const second = '6afdc9ab-8c31-47c6-8246-74ae2447e84a'
const content = { title: 'Serienkurs', description: 'Kapitel 1', exam_required: false }
const rows = [actor, second].map((id, i) => ({
  id,
  organisation_id: actor,
  course_sessions: [],
  published: false,
  archived_at: null,
  created_at: '2035-09-0' + (2 - i) + 'T10:00:00Z',
  time_zone: 'Europe/Berlin',
  delivery_type: 'online',
  venue: null,
  teaching_language: 'de',
  jobs: [],
  organisations: { name: 'Beispiel' },
  course_template_summary: content,
  course_templates: content,
}))
test('draft series changes need preview and archive needs separate review', async ({ page }) => {
  const requests: string[] = []
  let reviewed: unknown
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    const reply = (json: unknown) => route.fulfill({ json })
    switch (path) {
      case 'access':
        return reply({ can_admin: false, kinds: [] })
      case 'course_library': {
        const args = req.postData() ? req.postDataJSON() : null
        if (args?.p_lookup === 'facets') return reply({ lecturers: [], companies: [] })
        return reply(args?.run ? [rows[0]] : rows)
      }
      case 'course_card_readiness':
        return reply([])
      case 'course_series_for_run':
        return reply({
          revision: 'a'.repeat(64),
          time_zone: 'Europe/Berlin',
          runs: rows.map(({ id }) => ({
            id,
            editable: id === actor,
            sessions: [],
            pattern: {
              first_day: '2035-09-10',
              days: 1,
              start: '09:00',
              end: '16:00',
              weekdays: [1, 2, 3, 4, 5],
              excluded_dates: '',
            },
          })),
        })
      case 'revise_course_series': {
        const body = req.postDataJSON()
        requests.push(body.p_confirm ? 'confirm' : 'preview')
        if (body.p_confirm) expect({ ...body, p_confirm: false }).toEqual(reviewed)
        else reviewed = body
        return reply({ run_ids: body.p_confirm ? [actor] : [], conflicts: [] })
      }
      case 'archive_course_runs': {
        expect(req.postDataJSON()).toEqual({
          p_archive: true,
          p_items: rows.map(({ id, organisation_id, archived_at, published }) => ({
            id,
            organisation_id,
            archived_at,
            published,
          })),
        })
        requests.push('archive')
        return reply(2)
      }
      default:
        return route.fulfill({ status: 403, json: { code: '42501' } })
    }
  })
  await signIn(page)
  await page.goto('/courses?run=' + actor + '&view=course&section=dates')
  await page.getByRole('button', { name: 'Kursserie prüfen' }).click()
  await page.getByRole('checkbox', { name: 'Durchlauf 1 ändern' }).click()
  await page.getByLabel('Unterrichtstage').fill('2')
  await page.getByRole('button', { name: 'Terminänderungen prüfen' }).click()
  await expect(page.getByText('Neue Termine')).toBeVisible()
  expect(requests).toEqual(['preview'])
  await page.getByRole('button', { name: 'Serienänderungen speichern' }).click()
  await expect.poll(() => requests).toEqual(['preview', 'confirm'])
  await page.goto('/courses')
  await page.getByRole('button', { name: 'Weitere Aktionen' }).click()
  await page.getByRole('button', { name: 'Kursarchiv' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByRole('checkbox').first().click()
  await dialog.getByRole('checkbox').last().click()
  await dialog.getByRole('button', { name: /Auswahl prüfen/ }).click()
  expect(requests).toEqual(['preview', 'confirm'])
  await dialog.getByRole('button', { name: '2 Kurse archivieren' }).click()
  await expect.poll(() => requests).toEqual(['preview', 'confirm', 'archive'])
})
test('LTI callback clears secrets, rejects missing state and previews before publish', async ({ page }) => {
  const requests: string[] = []
  await page.route('**/backend/**', (route) => {
    const req = route.request()
    const path = new URL(req.url()).pathname.split('/').pop()
    if (path === 'lti_deep_link_review') {
      const action = req.postDataJSON().p_action
      requests.push(action)
      expect(req.postDataJSON().p_id).toBe(actor)
      return route.fulfill({
        json: {
          run_id: second,
          title: 'Übung',
          target_uri: 'https://example.test/lesson',
          published: requests.includes('publish'),
        },
      })
    }
    if (path === 'learning-lti') requests.push('unexpected')
    return route.fulfill({ status: 403, json: { code: '42501' } })
  })
  await signIn(page)
  await page.goto('/lti/authorize?login_hint=demo')
  await expect(page.getByText(/Die Anmeldung ist fehlgeschlagen/)).toBeVisible()
  await expect(page).toHaveURL(/\/lti\/authorize$/)
  await page.goto('/lti/selection#' + actor)
  await expect(page.getByText('Übung')).toBeVisible()
  await expect(page).toHaveURL(/\/lti\/selection$/)
  expect(requests).toEqual(['read'])
  await page.getByRole('button', { name: 'Auswahl veröffentlichen' }).click()
  await expect(page.getByText('Auswahl veröffentlicht.')).toBeVisible()
  expect(requests).toEqual(['read', 'publish', 'read'])
})
