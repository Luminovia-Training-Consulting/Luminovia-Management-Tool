import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
import { selectUiOption } from './helpers/select'
test('legacy reset links discard receipts and removal views use only safe reads', async ({ page }) => {
  const reads: string[] = [],
    bad: string[] = []
  await page.route('**/__portal/**', (route) => {
    bad.push('legacy')
    return route.abort()
  })
  await page.route('**/backend/**', (route) => {
    const request = route.request()
    const path = new URL(request.url()).pathname
    const reply = (json: unknown) => route.fulfill({ json })
    if (path.endsWith('/session_directory'))
      return reply(
        request.postDataJSON().p_lookup === 'roles'
          ? ['admin']
          : {
              id: actor,
              active: true,
              display_name: 'Test',
              luminovia_user_id: null,
              bio_de: null,
              bio_en: null,
              phone: null,
              time_zone: 'UTC',
            },
      )
    if (path.includes('/deletions/')) {
      const key = path.split('/').pop()
      if (request.method() === 'GET') {
        if (key === 'access') {
          reads.push(key)
          return reply({ can_admin: true, kinds: ['course_template'] })
        }
        if (key === 'operations') {
          reads.push(key)
          return reply({
            items: [{ operation_id: actor, id: actor, kind: 'course_template', status: 'pending' }],
          })
        }
        if (key === 'resources') {
          reads.push(key)
          return reply({
            items: [
              {
                id: actor,
                kind: 'course_template',
                label: 'Sichtbarer Kurs',
                owner_label: '',
                can_delete: true,
              },
            ],
            next_cursor: null,
          })
        }
      }
      bad.push(path)
      return route.abort()
    }
    return reply(null)
  })
  await signIn(page, ['users.manage'])
  for (const path of ['/reset-status', '/admin/reset', '/reset']) {
    await page.goto(path + '?complete=true#' + actor)
    await expect(page).toHaveURL(/\/admin$/)
    await expect(page.getByRole('link', { name: 'Löschvorgänge' }).first()).toBeVisible()
  }
  await page.getByRole('link', { name: 'Löschvorgänge' }).first().click()
  await expect(page.getByText('Kursvorlagen · Ausstehend')).toBeVisible()
  await selectUiOption(page, page.getByLabel('Datensatztyp', { exact: true }), 'Kursvorlagen')
  await page.getByRole('button', { name: 'Suchen', exact: true }).click()
  await expect(page.getByText('Sichtbarer Kurs')).toBeVisible()
  expect(reads).toContain('resources')
  expect(bad).toEqual([])
})
