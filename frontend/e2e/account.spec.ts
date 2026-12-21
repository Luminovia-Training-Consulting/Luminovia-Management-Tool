import { test, expect } from '@playwright/test'
import { actor, signIn } from './isolated-login'
test('requires a login and checks the active account before a confirmed password change', async ({
  page,
}) => {
  await page.route('**/backend/**', (route) => route.fulfill({ json: null }))
  await page.goto('/auth/password')
  await expect(page).toHaveURL(/\/login$/)
  await signIn(page, [])
  const calls: string[] = []
  await page.route('**/backend/**', (route) => {
    const path = new URL(route.request().url()).pathname.split('/').pop()!
    if (path === 'dashboard_preferences')
      return route.fulfill({
        json: {
          widget_order: ['teaching_day', 'activity', 'contracts', 'files', 'followups'],
          hidden_widgets: ['contracts'],
          version: 1,
        },
      })
    if (path === 'save_dashboard_preferences') {
      const body = route.request().postDataJSON()
      expect(body).toEqual({
        p_payload: {
          widget_order: ['followups', 'activity', 'contracts', 'files', 'teaching_day'],
          hidden_widgets: ['contracts'],
        },
        p_expected_version: 1,
      })
      return route.fulfill({ json: { ...body.p_payload, version: 2 } })
    }
    if (path === 'my_push_devices')
      return route.fulfill({ json: { devices: [], enabled: false, public_key: null } })
    if (path === 'ui_preferences')
      return route.fulfill({
        json: { theme: 'system', language: 'de', sidebar_collapsed: false, version: 1 },
      })
    if (path === 'user' && route.request().method() === 'PUT') {
      calls.push(...Object.keys(route.request().postDataJSON()))
      return route.fulfill({ json: { id: actor, email: 'profile@example.invalid' } })
    }
    return route.fallback()
  })
  await page.goto('/security')
  await expect(page.getByText('Kontosprache')).toBeVisible()
  await page.getByRole('button', { name: 'Übersicht anpassen' }).click()
  await page.getByRole('button', { name: 'Nach unten', exact: true }).click()
  await page.getByRole('button', { name: 'Übersicht speichern' }).click()
  await expect(page.getByText('Übersicht gespeichert.')).toBeVisible()
  await page.getByRole('button', { name: 'Geräte anzeigen' }).click()
  await expect(page.getByText('Push ist auf dieser Installation nicht aktiviert.')).toBeVisible()
  await page.getByLabel('Neue E-Mail-Adresse').fill('new@example.invalid')
  await page.getByRole('button', { name: 'E-Mail-Adresse ändern' }).click()
  await expect(page.getByText(/Prüfe deine Postfächer/)).toBeVisible()
  await page.getByRole('link', { name: 'Passwort ändern' }).click()
  await page.getByLabel('Neues Passwort').fill('ExampleTest1!')
  await page.getByLabel('Passwort wiederholen').fill('MismatchTest1!')
  await page.getByRole('button', { name: 'Passwort speichern' }).click()
  await expect(page.getByText(/Beide Eingaben/)).toBeVisible()
  expect(calls).toEqual(['email'])
  await page.getByLabel('Passwort wiederholen').fill('ExampleTest1!')
  await page.getByRole('button', { name: 'Passwort speichern' }).click()
  await expect(page.getByText('Dein Passwort wurde geändert.')).toBeVisible()
  expect(calls).toEqual(['email', 'password'])
})
