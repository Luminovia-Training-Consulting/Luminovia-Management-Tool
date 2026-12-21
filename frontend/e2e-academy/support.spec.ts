import { test, expect } from '@playwright/test'
import { signInAcademy, installationId } from './academy-login'
test('a dedicated diagnostic identity cannot become a portal session', async ({ page }) => {
  await page.route('**/backend/**', (route) => route.fulfill({ json: null }))
  await signInAcademy(page, true)
  let grants = 0
  await page.route('**/backend/**', (route) => {
    const name = new URL(route.request().url()).pathname.split('/').pop()
    if (name === 'portal_access') return route.fulfill({ status: 403, json: { code: '42501' } })
    if (name === 'get_my_permissions') grants++
    if (name === 'academy_support_access') {
      expect(route.request().postDataJSON().p_action).toBe('list')
      return route.fulfill({
        json: {
          action: 'list',
          installation_id: installationId,
          can_manage: false,
          can_issue: false,
          can_read: true,
          grants: [],
        },
      })
    }
    return route.fallback()
  })
  await page.goto('/support/access')
  await expect(page.getByText('Keine Freigaben vorhanden.')).toBeVisible({ timeout: 15000 })
  await expect(page.getByRole('button', { name: 'Freigabe prüfen' })).toHaveCount(0)
  await page.goto('/settings')
  await expect(page).toHaveURL(/\/support\/access$/)
  await expect(page.getByText('Keine Freigaben vorhanden.')).toBeVisible()
  expect(grants).toBe(0)
})
