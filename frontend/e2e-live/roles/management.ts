import { expect, type Page } from '@playwright/test'
import { loginAs, trackErrors, visitRoute } from './helpers'

export async function runManagementRoleCheck(page: Page) {
  const tracker = trackErrors(page)

  await loginAs(page, 'management')

  await visitRoute(page, '/')
  await expect(page.getByRole('heading', { name: 'Übersicht' })).toBeVisible()

  await visitRoute(page, '/calendar')
  await expect(page.getByRole('heading', { name: 'Kalender' })).toBeVisible()

  await visitRoute(page, '/courses')
  await expect(page.getByRole('heading', { name: 'Kursübersicht' })).toBeVisible()

  await visitRoute(page, '/admin/lecturer-blocks')
  await expect(page.getByRole('heading', { name: 'Dozentensperren', level: 2 })).toBeVisible()
  await expect(page.getByText('Der Dienst ist nicht erreichbar')).toHaveCount(0)

  await visitRoute(page, '/admin/finance')
  await expect(page.getByRole('heading', { name: /Alle Rechnungen|Rechnungsbuch/ })).toBeVisible()

  await visitRoute(page, '/help')
  await expect(page.getByRole('heading', { name: /Hilfe/, level: 2 })).toBeVisible()

  tracker.assertClean()
}
